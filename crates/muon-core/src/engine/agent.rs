//! Runtime state of one agent (a thread, a fork, or a subagent).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::compaction::ContextState;
use super::elapsed::TurnClock;
use super::emitter::Emitter;
use crate::attachments::Attached;
use crate::extensions::external_agents::ExternalAgentSpec;
use crate::protocol::{
    AgentEvent, AgentInfo, AgentOptions, AgentStatus, MemberId, Millis, Reminder, Schedule, Usage,
    now_ms,
};
use crate::store::ThreadRecord;
use crate::tools::{ReadLedger, ToolSet};

/// The Messages API history plus what's needed to fork and diff.
#[derive(Default)]
pub(crate) struct Conversation {
    pub messages: Vec<Value>,
    pub turn_ends: Vec<usize>,
    pub checkpoints: BTreeMap<u32, String>,
    pub base_sha: Option<String>,
    /// Moved to Done (threads only).
    pub archived: bool,
    /// Kept on top and never auto-archived (threads only).
    pub pinned: bool,
    /// Renamed by the user: never named automatically again (threads only).
    pub title_locked: bool,
    /// The sidebar folder it's in (threads only).
    pub folder_id: Option<String>,
    /// Moved by the user: never moved automatically again (threads only).
    pub folder_locked: bool,
    /// What it waits for before it starts, for a scheduled thread (see `schedule`).
    pub schedule: Option<Schedule>,
    /// Reminders its agent set that haven't fired (threads only).
    pub reminders: Vec<Reminder>,
}

/// The result recorded for a tool call whose real result was never saved.
const INTERRUPTED_RESULT: &str = "Interrupted: this call's result was lost (Muon was saving \
     mid-step or closed). Check the current state before relying on it.";

impl Conversation {
    /// Restore a saved thread, repairing a history saved by an older version
    /// mid-round (see [`close_unanswered_tool_calls`]).
    pub fn restore(record: ThreadRecord) -> (AgentInfo, Self) {
        let mut messages = record.messages;
        close_unanswered_tool_calls(&mut messages);
        let conversation = Self {
            messages,
            turn_ends: record.turn_ends,
            checkpoints: record.checkpoints,
            base_sha: record.base_sha,
            archived: record.archived,
            pinned: record.pinned,
            title_locked: record.title_locked,
            folder_id: record.folder_id,
            folder_locked: record.folder_locked,
            schedule: record.schedule,
            reminders: record.reminders,
        };
        (record.info, conversation)
    }

    /// The text of the last assistant reply.
    pub fn last_reply(&self) -> String {
        let last = self
            .messages
            .iter()
            .rev()
            .find(|m| m["role"] == "assistant");
        let blocks = last.and_then(|m| m["content"].as_array());
        let text: Vec<&str> = blocks
            .map(|b| {
                b.iter()
                    .filter(|b| b["type"] == "text")
                    .filter_map(|b| b["text"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        text.join("\n\n")
    }

    pub fn next_turn(&self) -> u32 {
        self.turn_ends.len() as u32 + 1
    }

    pub fn push_user_text(&mut self, text: &str) {
        self.push_user_blocks(vec![json!({ "type": "text", "text": text })]);
    }

    /// Add what the user sent: their attachments, then their text.
    pub fn push_user_message(&mut self, message: &UserMessage) {
        let mut blocks = message.attached.blocks.clone();
        // The API rejects empty text blocks; a message can be attachments alone.
        if !message.text.is_empty() {
            blocks.push(json!({ "type": "text", "text": message.text }));
        }
        self.push_user_blocks(blocks);
    }

    /// Add user content. If the history already ends with a user message (a turn
    /// was stopped before the model answered), extend it to keep roles alternating.
    fn push_user_blocks(&mut self, blocks: Vec<Value>) {
        match self.messages.last_mut() {
            Some(last) if last["role"] == "user" => {
                if let Some(s) = last["content"].as_str().map(str::to_owned) {
                    last["content"] = json!([{ "type": "text", "text": s }]);
                }
                if let Some(content) = last["content"].as_array_mut() {
                    content.extend(blocks);
                }
            }
            _ => self
                .messages
                .push(json!({ "role": "user", "content": blocks })),
        }
    }
}

/// A message from the user: their text and the files they attached.
#[derive(Debug, Default)]
pub(crate) struct UserMessage {
    pub text: String,
    pub attached: Attached,
    /// External agents it also mentioned, who answer before the agent does.
    pub ask_first: Vec<ExternalAgentSpec>,
    /// Who sent it, on a shared host: whose turn it starts. `None` is this
    /// machine's own person.
    pub by: Option<MemberId>,
}

impl From<String> for UserMessage {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl From<&str> for UserMessage {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

/// A turn waiting in a thread's inbox.
pub(crate) enum Inbound {
    /// A message sent while the thread was idle.
    Message(UserMessage),
    /// The turn of a message sent while the agent worked (the UI shows it as
    /// pending until delivered). The message waits in
    /// `PendingMessages::queued`, where it can still be withdrawn or promoted.
    Queued(String),
    /// Not a message: run the last turn's failed step again.
    Retry,
}

/// What a thread's worker runs next (see [`Agent::next_turn`]).
pub(crate) enum NextTurn {
    /// A user message; `message_id` is set when the UI showed it as pending.
    Message {
        message: UserMessage,
        message_id: Option<String>,
    },
    Retry,
}

/// Messages the user sent while the agent was working, until delivered.
#[derive(Default)]
struct PendingMessages {
    /// To deliver at the agent's next step, in order.
    steering: Vec<(String, UserMessage)>,
    /// Queued as new turns, not yet started. One missing when its turn comes
    /// up was withdrawn or promoted, and that turn is skipped.
    queued: HashMap<String, UserMessage>,
    /// Promoted by "interrupt now": they run next, before the inbox, in the
    /// order promoted (see [`Agent::interrupt_with`]).
    promoted: VecDeque<(String, UserMessage)>,
}

/// Turn bookkeeping, so a stop requested while a message waits in the inbox
/// (or is just starting) stops that turn instead of being lost.
struct Turns {
    /// Cancels the current turn. Replaced at the start of each thread turn;
    /// a subagent's token is a child of its parent's, so stopping a thread stops its subagents.
    token: CancellationToken,
    /// Cancels the thread's work outside its turns: direct chats with its
    /// subagents. Replaced at each stop.
    side: CancellationToken,
    /// Messages ever queued, and turns ever started (the inbox is FIFO, so
    /// message n starts turn n).
    queued: u64,
    started: u64,
    /// Turns up to this number were stopped before they started.
    stopped_through: u64,
    /// A turn has started and its status hasn't said it ended. Its status
    /// only turns active once its hooks have run, and a message sent in
    /// between must still wait for it, as one that can be withdrawn.
    running: bool,
    /// Stops so far, and how many there had been when the worker took the
    /// promoted message whose turn is about to start (see [`Agent::start_turn`]).
    stops: u64,
    promoted: Option<u64>,
}

pub(crate) struct Agent {
    pub info: AgentInfo,
    /// The current title; `info.title` is the one it was created with.
    title: Mutex<String>,
    pub system_prompt: String,
    pub tools: ToolSet,
    pub options: Mutex<AgentOptions>,
    pub conversation: tokio::sync::Mutex<Conversation>,
    pub usage: Mutex<Usage>,
    turns: Mutex<Turns>,
    /// Queue of user messages (threads only).
    inbox: Option<mpsc::UnboundedSender<Inbound>>,
    /// In-flight tool calls, used to describe what the agent is doing.
    running: Mutex<Vec<(String, String)>>,
    status: Mutex<AgentStatus>,
    /// When the agent last emitted anything; idle threads move to Done after a while.
    last_activity: AtomicU64,
    pending: Mutex<PendingMessages>,
    /// Wakes an idle worker when a message is promoted.
    promoted_ready: Notify,
    /// Cancelled once the agent is deleted: it stops for good, and its
    /// worker ends. Every later turn and side job is a child of it.
    retired: CancellationToken,
    /// The task that runs a thread's turns in order (threads only).
    worker: Mutex<Option<JoinHandle<()>>>,
    /// What it has read, for efficient reads (see `tools::reads`).
    pub reads: Arc<ReadLedger>,
    /// How full its context is, for compaction (see `compaction`).
    pub context: Mutex<ContextState>,
    /// How long its current turn has run (see `elapsed`).
    pub clock: Mutex<TurnClock>,
    /// It works with its own tools alone: no subagents, questions, widgets
    /// or task list. Scouts run like this.
    pub own_tools_only: bool,
}

impl Agent {
    pub fn new(
        info: AgentInfo,
        system_prompt: String,
        tools: ToolSet,
        conversation: Conversation,
        turn: CancellationToken,
        inbox: Option<mpsc::UnboundedSender<Inbound>>,
    ) -> Self {
        let retired = CancellationToken::new();
        Self {
            options: Mutex::new(info.options.clone()),
            title: Mutex::new(info.title.clone()),
            info,
            system_prompt,
            tools,
            conversation: tokio::sync::Mutex::new(conversation),
            usage: Mutex::new(Usage::default()),
            turns: Mutex::new(Turns {
                token: turn,
                side: retired.child_token(),
                queued: 0,
                started: 0,
                stopped_through: 0,
                running: false,
                stops: 0,
                promoted: None,
            }),
            inbox,
            running: Mutex::new(Vec::new()),
            status: Mutex::new(AgentStatus::Idle),
            last_activity: AtomicU64::new(now_ms()),
            pending: Mutex::new(PendingMessages::default()),
            promoted_ready: Notify::new(),
            retired,
            worker: Mutex::new(None),
            reads: Arc::default(),
            context: Mutex::default(),
            clock: Mutex::default(),
            own_tools_only: false,
        }
    }

    /// This agent, limited to its own tools.
    pub fn with_own_tools_only(mut self) -> Self {
        self.own_tools_only = true;
        self
    }

    pub fn status(&self) -> AgentStatus {
        *self.status.lock().expect("status lock")
    }

    pub fn last_activity(&self) -> Millis {
        self.last_activity.load(Ordering::Relaxed)
    }

    /// Restores the time of the last recorded event after a restart.
    pub fn set_last_activity(&self, at: Millis) {
        self.last_activity.store(at, Ordering::Relaxed);
    }

    pub fn cwd(&self) -> PathBuf {
        PathBuf::from(&self.info.cwd)
    }

    pub fn title(&self) -> String {
        self.title.lock().expect("title lock").clone()
    }

    pub fn set_title(&self, title: &str) {
        *self.title.lock().expect("title lock") = title.to_owned();
    }

    pub fn options(&self) -> AgentOptions {
        self.options.lock().expect("options lock").clone()
    }

    pub fn inbox(&self) -> Option<&mpsc::UnboundedSender<Inbound>> {
        self.inbox.as_ref()
    }

    /// Queue a user message; it starts a turn once the current one ends.
    pub fn queue_message(
        &self,
        message: impl Into<UserMessage>,
        message_id: Option<String>,
    ) -> Result<()> {
        let message = message.into();
        match message_id {
            Some(id) => self.enqueue(Inbound::Queued(id.clone()), Some((id, message))),
            None => self.enqueue(Inbound::Message(message), None),
        }
    }

    /// Queue a run of the last turn's failed step, as if it were a message.
    pub fn queue_retry(&self) -> Result<()> {
        self.enqueue(Inbound::Retry, None)
    }

    /// Send `inbound`, holding a queued message's text and files in `pending` until its turn.
    fn enqueue(&self, inbound: Inbound, pending: Option<(String, UserMessage)>) -> Result<()> {
        let inbox = self
            .inbox
            .as_ref()
            .ok_or_else(|| anyhow!("Subagents only take instructions from their parent"))?;
        // Counted under the lock so a concurrent stop sees this message.
        let mut turns = self.turns.lock().expect("turns lock");
        if let Some((id, message)) = pending {
            self.pending
                .lock()
                .expect("pending lock")
                .queued
                .insert(id, message);
        }
        inbox
            .send(inbound)
            .map_err(|_| anyhow!("This thread has stopped"))?;
        turns.queued += 1;
        Ok(())
    }

    /// Working, or with a turn waiting to start: a new message would have to wait.
    pub fn is_busy(&self) -> bool {
        let turns = self.turns.lock().expect("turns lock");
        self.status().is_active()
            || turns.running
            || turns.queued > turns.started
            || turns.promoted.is_some()
            || self.has_promoted()
    }

    /// Deliver `message` at the agent's next step, without stopping it.
    pub fn steer(&self, message_id: String, message: UserMessage) {
        self.pending
            .lock()
            .expect("pending lock")
            .steering
            .push((message_id, message));
    }

    pub fn has_steering(&self) -> bool {
        !self
            .pending
            .lock()
            .expect("pending lock")
            .steering
            .is_empty()
    }

    pub fn take_steering(&self) -> Vec<(String, UserMessage)> {
        std::mem::take(&mut self.pending.lock().expect("pending lock").steering)
    }

    /// Whether queued message `message_id` is still waiting for its turn.
    pub fn is_waiting(&self, message_id: &str) -> bool {
        let pending = self.pending.lock().expect("pending lock");
        pending.queued.contains_key(message_id)
            || pending.promoted.iter().any(|(id, _)| id == message_id)
    }

    /// Withdraw a message that hasn't been delivered. False if it already was.
    pub fn withdraw(&self, message_id: &str) -> bool {
        let mut pending = self.pending.lock().expect("pending lock");
        if let Some(i) = pending.steering.iter().position(|(id, _)| id == message_id) {
            pending.steering.remove(i);
            return true;
        }
        if pending.queued.remove(message_id).is_some() {
            return true;
        }
        if let Some(i) = pending.promoted.iter().position(|(id, _)| id == message_id) {
            pending.promoted.remove(i);
            return true;
        }
        false
    }

    /// Withdraw every undelivered message; returns their ids.
    pub fn withdraw_all(&self) -> Vec<String> {
        let mut pending = self.pending.lock().expect("pending lock");
        let mut ids: Vec<String> = pending.steering.drain(..).map(|(id, _)| id).collect();
        ids.extend(pending.queued.drain().map(|(id, _)| id));
        ids.extend(pending.promoted.drain(..).map(|(id, _)| id));
        ids
    }

    /// "Interrupt now": stop the current turn (and its subagents, tools and
    /// side work, as [`Self::cancel`] does) and run the waiting message
    /// `message_id` next, attachments and all. Unlike a stop, the turns
    /// queued behind it aren't stopped: they run after it, in order.
    ///
    /// The inbox is a FIFO channel and can't be reordered, so the message
    /// moves to `promoted`, which the worker reads before the inbox (see
    /// [`Self::next_turn`]). A queued message's own turn in the inbox finds
    /// it gone and is skipped, like a withdrawn one's. Steering waiting
    /// behind it joins the promoted turn at its first step.
    pub fn interrupt_with(&self, message_id: &str) -> Result<()> {
        let mut turns = self.turns.lock().expect("turns lock");
        {
            let mut pending = self.pending.lock().expect("pending lock");
            let steering = pending.steering.iter().position(|(id, _)| id == message_id);
            let message = match steering {
                Some(i) => Some(pending.steering.remove(i).1),
                None => pending.queued.remove(message_id),
            };
            match message {
                Some(message) => pending.promoted.push_back((message_id.to_owned(), message)),
                // Clicked twice before it started: it's already next.
                None if pending.promoted.iter().any(|(id, _)| id == message_id) => {}
                None if !self.status().is_active() => {
                    return Err(anyhow!("This thread isn't working"));
                }
                None => return Err(anyhow!("That message was already delivered")),
            }
        }
        turns.token.cancel();
        turns.side.cancel();
        turns.side = self.retired.child_token();
        drop(turns);
        self.promoted_ready.notify_one();
        Ok(())
    }

    /// A message was promoted and hasn't started yet: the turn it
    /// interrupted leaves its late steering to it.
    pub fn has_promoted(&self) -> bool {
        !self
            .pending
            .lock()
            .expect("pending lock")
            .promoted
            .is_empty()
    }

    /// What the worker runs next: a promoted message, else the next turn in
    /// the inbox. Waits for one; `None` once the agent is retired.
    pub async fn next_turn(
        &self,
        inbox: &mut mpsc::UnboundedReceiver<Inbound>,
    ) -> Option<NextTurn> {
        loop {
            if self.is_retired() {
                return None;
            }
            if let Some((message_id, message)) = self.take_promoted() {
                let message_id = Some(message_id);
                return Some(NextTurn::Message {
                    message,
                    message_id,
                });
            }
            let inbound = tokio::select! {
                biased;
                () = self.until_retired() => return None,
                () = self.promoted_ready.notified() => continue,
                inbound = inbox.recv() => inbound?,
            };
            match inbound {
                Inbound::Message(message) => {
                    let message_id = None;
                    return Some(NextTurn::Message {
                        message,
                        message_id,
                    });
                }
                Inbound::Retry => return Some(NextTurn::Retry),
                Inbound::Queued(id) => {
                    if let Some(message) = self.deliver_queued(&id) {
                        let message_id = Some(id);
                        return Some(NextTurn::Message {
                            message,
                            message_id,
                        });
                    }
                }
            }
        }
    }

    /// Take the next promoted message, noting the stops so far: its turn
    /// isn't in the inbox's numbering (see [`Self::start_turn`]).
    fn take_promoted(&self) -> Option<(String, UserMessage)> {
        let mut turns = self.turns.lock().expect("turns lock");
        let promoted = self
            .pending
            .lock()
            .expect("pending lock")
            .promoted
            .pop_front()?;
        turns.promoted = Some(turns.stops);
        Some(promoted)
    }

    /// Called as a queued message's turn comes up: the message, or `None` if
    /// it was withdrawn or promoted (its turn is skipped).
    fn deliver_queued(&self, message_id: &str) -> Option<UserMessage> {
        let message = self
            .pending
            .lock()
            .expect("pending lock")
            .queued
            .remove(message_id);
        if message.is_none() {
            self.turns.lock().expect("turns lock").started += 1;
        }
        message
    }

    pub fn turn_token(&self) -> CancellationToken {
        self.turns.lock().expect("turns lock").token.clone()
    }

    /// Begin the turn for the next queued message. Its token starts out
    /// cancelled if a stop was requested after the message was queued.
    pub fn start_turn(&self) -> CancellationToken {
        let mut turns = self.turns.lock().expect("turns lock");
        turns.token = self.retired.child_token();
        turns.running = true;
        let stopped = match turns.promoted.take() {
            // Promoted ahead of the inbox: stopped only by a stop since it was taken.
            Some(stops) => turns.stops > stops,
            None => {
                turns.started += 1;
                turns.started <= turns.stopped_through
            }
        };
        if stopped {
            turns.token.cancel();
        }
        turns.token.clone()
    }

    /// Stop the current turn, every turn already queued, and side work.
    pub fn cancel(&self) {
        let mut turns = self.turns.lock().expect("turns lock");
        turns.token.cancel();
        turns.stopped_through = turns.queued;
        turns.stops += 1;
        turns.side.cancel();
        turns.side = self.retired.child_token();
    }

    /// A token for work the thread does outside its turns, stopped with the
    /// thread (see [`Self::cancel`]) and when it's deleted.
    pub fn side_token(&self) -> CancellationToken {
        self.turns.lock().expect("turns lock").side.child_token()
    }

    /// Stop for good, as the agent is deleted: its turn, its side work and
    /// its worker, which ends once the turn has wound down.
    pub fn retire(&self) {
        self.retired.cancel();
        self.cancel();
    }

    pub fn is_retired(&self) -> bool {
        self.retired.is_cancelled()
    }

    /// Resolves once the agent is retired.
    pub async fn until_retired(&self) {
        self.retired.cancelled().await
    }

    pub fn set_worker(&self, worker: JoinHandle<()>) {
        *self.worker.lock().expect("worker lock") = Some(worker);
    }

    pub fn take_worker(&self) -> Option<JoinHandle<()>> {
        self.worker.lock().expect("worker lock").take()
    }

    pub fn emit(&self, emitter: &Emitter, event: AgentEvent) {
        // Compaction (server- or client-side) can hide earlier reads from the
        // model, so nothing counts as already read after one.
        if matches!(event, AgentEvent::Compacted { .. }) {
            self.reads.reset();
        }
        self.last_activity.store(now_ms(), Ordering::Relaxed);
        emitter.emit(&self.info.root_id, &self.info.id, event);
    }

    pub fn set_status(&self, emitter: &Emitter, status: AgentStatus, activity: Option<String>) {
        if !status.is_active() {
            self.turns.lock().expect("turns lock").running = false;
        }
        *self.status.lock().expect("status lock") = status;
        self.emit(emitter, AgentEvent::Status { status, activity });
    }

    pub fn add_usage(&self, emitter: &Emitter, delta: &Usage) {
        // Published under the lock, so totals from concurrent calls (a title
        // call beside a turn) go out in order.
        let mut usage = self.usage.lock().expect("usage lock");
        usage.add(delta);
        self.emit(emitter, AgentEvent::Usage { usage: *usage });
    }

    pub fn tool_started(&self, emitter: &Emitter, call_id: &str, title: &str) {
        self.running
            .lock()
            .expect("running lock")
            .push((call_id.to_owned(), title.to_owned()));
        self.report_running(emitter);
    }

    pub fn tool_finished(&self, emitter: &Emitter, call_id: &str) {
        self.running
            .lock()
            .expect("running lock")
            .retain(|(id, _)| id != call_id);
        if !self.running.lock().expect("running lock").is_empty() {
            self.report_running(emitter);
        }
    }

    /// Re-announce `Working` with a description of the calls in flight.
    pub fn report_running(&self, emitter: &Emitter) {
        let activity = {
            let running = self.running.lock().expect("running lock");
            match running.as_slice() {
                [] => return,
                [(_, title)] => title.clone(),
                [(_, title), rest @ ..] => format!("{title} +{} more", rest.len()),
            }
        };
        self.set_status(emitter, AgentStatus::Working, Some(activity));
    }

    /// What to save. A save can happen mid-round (after the model asked for
    /// tools, before their results), so the saved history gets "interrupted"
    /// results for unanswered calls and is always a valid request on its own.
    /// The live conversation is untouched; the round's real results replace
    /// the placeholders at the next save.
    pub fn to_record(&self, conversation: &Conversation) -> ThreadRecord {
        let mut info = self.info.clone();
        info.options = self.options();
        info.title = self.title();
        let mut messages = conversation.messages.clone();
        close_unanswered_tool_calls(&mut messages);
        ThreadRecord {
            info,
            base_sha: conversation.base_sha.clone(),
            messages,
            turn_ends: conversation.turn_ends.clone(),
            checkpoints: conversation.checkpoints.clone(),
            archived: conversation.archived,
            pinned: conversation.pinned,
            title_locked: conversation.title_locked,
            folder_id: conversation.folder_id.clone(),
            folder_locked: conversation.folder_locked,
            schedule: conversation.schedule.clone(),
            reminders: conversation.reminders.clone(),
        }
    }
}

/// Make every assistant `tool_use` answered by a `tool_result` in the next
/// message, as the Messages API requires. Unanswered calls get an `is_error`
/// result saying they were interrupted, rather than dropping the assistant
/// message, so the model keeps what it said and knows what it attempted.
/// Results go first in a following user message, or in a new trailing one.
/// Never inserts a message mid-history, so `turn_ends` stay valid.
pub(crate) fn close_unanswered_tool_calls(messages: &mut Vec<Value>) {
    for i in 0..messages.len() {
        let missing = unanswered_tool_ids(&messages[i], messages.get(i + 1));
        if missing.is_empty() {
            continue;
        }
        let results = missing.iter().map(|id| interrupted_result(id));
        match messages.get_mut(i + 1) {
            Some(next) if next["role"] == "user" => {
                let mut content: Vec<Value> = results.collect();
                content.extend(content_blocks(next));
                next["content"] = Value::Array(content);
            }
            Some(_) => {}
            None => {
                messages.push(json!({ "role": "user", "content": results.collect::<Vec<_>>() }))
            }
        }
    }
}

/// Ids of `message`'s tool calls that `next` doesn't answer.
fn unanswered_tool_ids(message: &Value, next: Option<&Value>) -> Vec<String> {
    if message["role"] != "assistant" {
        return Vec::new();
    }
    let answered: Vec<&str> = next
        .filter(|m| m["role"] == "user")
        .and_then(|m| m["content"].as_array())
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "tool_result")
        .filter_map(|b| b["tool_use_id"].as_str())
        .collect();
    message["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| b["id"].as_str())
        .filter(|id| !answered.contains(id))
        .map(str::to_owned)
        .collect()
}

fn interrupted_result(tool_use_id: &str) -> Value {
    json!({
        "type": "tool_result",
        "tool_use_id": tool_use_id,
        "content": INTERRUPTED_RESULT,
        "is_error": true,
    })
}

/// A message's content as blocks (string content becomes one text block).
fn content_blocks(message: &Value) -> Vec<Value> {
    match &message["content"] {
        Value::String(text) => vec![json!({ "type": "text", "text": text })],
        Value::Array(blocks) => blocks.clone(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use super::*;
    use crate::protocol::{AgentKind, Effort, PermissionMode};

    pub(crate) fn thread_info(id: &str) -> AgentInfo {
        AgentInfo {
            id: id.into(),
            parent_id: None,
            root_id: id.into(),
            project_id: "p".into(),
            kind: AgentKind::Thread,
            title: "Build".into(),
            color: 0,
            options: AgentOptions {
                model: "m".into(),
                effort: Effort::Low,
                mode: PermissionMode::FullAuto,
            },
            cwd: ".".into(),
            branch: None,
            forked_from: None,
            created_at: 0,
            updates_context: false,
            runner: None,
            started_by: None,
        }
    }

    struct Nowhere;

    impl crate::engine::EventSink for Nowhere {
        fn emit(&self, _envelope: &crate::protocol::Envelope) {}
    }

    /// The current turn ends, as its status says.
    fn end_turn(agent: &Agent) {
        let emitter = Emitter::for_hub(std::sync::Arc::new(Nowhere));
        agent.set_status(&emitter, crate::protocol::AgentStatus::Idle, None);
    }

    #[tokio::test]
    async fn a_turn_is_busy_from_its_start_until_its_status_ends_it() {
        let (agent, mut inbox) = thread_agent();
        agent.queue_message("one", None).unwrap();
        assert!(agent.is_busy(), "waiting in the inbox");
        next_message(&agent, &mut inbox).await;
        agent.start_turn();
        // Its hooks run before its status turns active: a message sent now
        // still waits behind it, where it can be withdrawn.
        assert!(agent.is_busy(), "started, status still idle");
        end_turn(&agent);
        assert!(!agent.is_busy());
    }

    fn thread_agent() -> (Agent, mpsc::UnboundedReceiver<Inbound>) {
        let (inbox, messages) = mpsc::unbounded_channel();
        let agent = Agent::new(
            thread_info("t"),
            String::new(),
            ToolSet::read_only(),
            Conversation::default(),
            CancellationToken::new(),
            Some(inbox),
        );
        (agent, messages)
    }

    #[test]
    fn a_stop_while_a_message_is_queued_stops_its_turn() {
        let (agent, _messages) = thread_agent();
        agent.queue_message("first", None).unwrap();
        agent.cancel();
        assert!(agent.start_turn().is_cancelled());

        agent.queue_message("second", None).unwrap();
        assert!(!agent.start_turn().is_cancelled(), "later messages run");
    }

    #[test]
    fn a_stop_while_idle_does_not_stop_the_next_turn() {
        let (agent, _messages) = thread_agent();
        agent.cancel();
        agent.queue_message("next", None).unwrap();
        assert!(!agent.start_turn().is_cancelled());
    }

    #[test]
    fn a_stop_mid_turn_stops_it_and_what_was_queued_behind_it() {
        let (agent, _messages) = thread_agent();
        agent.queue_message("one", None).unwrap();
        let current = agent.start_turn();
        agent.queue_message("two", None).unwrap();
        agent.cancel();
        assert!(current.is_cancelled());
        assert!(agent.start_turn().is_cancelled());
        agent.queue_message("three", None).unwrap();
        assert!(!agent.start_turn().is_cancelled());
    }

    /// The id of the message the worker would run next (`None` for one sent while idle).
    async fn next_message(
        agent: &Agent,
        inbox: &mut mpsc::UnboundedReceiver<Inbound>,
    ) -> Option<String> {
        match agent.next_turn(inbox).await {
            Some(NextTurn::Message { message_id, .. }) => message_id,
            _ => panic!("expected a message"),
        }
    }

    #[tokio::test]
    async fn interrupting_runs_the_message_next_and_keeps_the_rest_in_order() {
        let (agent, mut inbox) = thread_agent();
        agent.queue_message("current", None).unwrap();
        assert_eq!(next_message(&agent, &mut inbox).await, None);
        let current = agent.start_turn();
        agent.queue_message("A", Some("a".into())).unwrap();
        agent.queue_message("B", Some("b".into())).unwrap();
        agent.queue_message("C", Some("c".into())).unwrap();

        agent.interrupt_with("b").unwrap();
        assert!(current.is_cancelled());
        for id in ["b", "a", "c"] {
            assert_eq!(next_message(&agent, &mut inbox).await.as_deref(), Some(id));
            assert!(!agent.start_turn().is_cancelled(), "{id} runs");
        }
        // B's own turn in the inbox is skipped.
        let more = tokio::time::timeout(Duration::from_millis(50), agent.next_turn(&mut inbox));
        assert!(more.await.is_err());
        end_turn(&agent);
        assert!(!agent.is_busy());
        assert!(agent.interrupt_with("b").is_err(), "already delivered");
    }

    #[tokio::test]
    async fn interrupting_with_steering_promotes_it() {
        let (agent, mut inbox) = thread_agent();
        agent.queue_message("current", None).unwrap();
        next_message(&agent, &mut inbox).await;
        let current = agent.start_turn();
        agent.queue_message("A", Some("a".into())).unwrap();
        agent.steer("s".into(), "S".into());
        agent.interrupt_with("s").unwrap();
        assert!(current.is_cancelled());
        assert!(!agent.has_steering());
        assert_eq!(next_message(&agent, &mut inbox).await.as_deref(), Some("s"));
        assert!(!agent.start_turn().is_cancelled());
        assert_eq!(next_message(&agent, &mut inbox).await.as_deref(), Some("a"));
    }

    #[tokio::test]
    async fn a_promoted_message_survives_an_earlier_stop_but_not_a_later_one() {
        let (agent, mut inbox) = thread_agent();
        agent.queue_message("current", None).unwrap();
        next_message(&agent, &mut inbox).await;
        agent.start_turn();
        // Stopped with A waiting: A's turn is stopped (and its message withdrawn).
        agent.queue_message("A", Some("a".into())).unwrap();
        agent.cancel();
        assert_eq!(agent.withdraw_all(), ["a"]);
        agent.queue_message("B", Some("b".into())).unwrap();
        agent.interrupt_with("b").unwrap();
        assert_eq!(next_message(&agent, &mut inbox).await.as_deref(), Some("b"));
        assert!(
            !agent.start_turn().is_cancelled(),
            "the earlier stop doesn't stop it"
        );

        agent.queue_message("C", Some("c".into())).unwrap();
        agent.interrupt_with("c").unwrap();
        assert_eq!(next_message(&agent, &mut inbox).await.as_deref(), Some("c"));
        agent.cancel();
        assert!(
            agent.start_turn().is_cancelled(),
            "a stop as it starts stops it"
        );
    }

    #[test]
    fn interrupting_needs_a_waiting_message() {
        let (agent, _inbox) = thread_agent();
        let idle = agent.interrupt_with("m").unwrap_err();
        assert_eq!(idle.to_string(), "This thread isn't working");
    }

    #[test]
    fn push_user_text_keeps_roles_alternating() {
        let mut conversation = Conversation::default();
        conversation.push_user_text("one");
        conversation.push_user_text("two");
        assert_eq!(conversation.messages.len(), 1);
        assert_eq!(conversation.messages[0]["content"][1]["text"], "two");

        conversation
            .messages
            .push(json!({"role": "assistant", "content": [{"type": "text", "text": "hi"}]}));
        conversation.push_user_text("three");
        assert_eq!(conversation.messages.len(), 3);
    }

    fn assistant_calling(ids: &[&str]) -> Value {
        let calls: Vec<Value> = ids
            .iter()
            .map(|id| json!({"type": "tool_use", "id": id, "name": "bash", "input": {}}))
            .collect();
        json!({"role": "assistant", "content": calls})
    }

    /// Every tool_use is answered, first thing, by the next (user) message.
    fn assert_valid(messages: &[Value]) {
        for (i, message) in messages.iter().enumerate() {
            let ids = unanswered_tool_ids(message, messages.get(i + 1));
            assert!(ids.is_empty(), "unanswered {ids:?} in {messages:#?}");
        }
        for pair in messages.windows(2) {
            assert_ne!(pair[0]["role"], pair[1]["role"], "roles alternate");
        }
    }

    #[test]
    fn a_save_mid_round_is_a_valid_history() {
        let mut conversation = Conversation::default();
        conversation.push_user_text("Build it");
        conversation.messages.push(assistant_calling(&["c1", "c2"]));

        let mut messages = conversation.messages.clone();
        close_unanswered_tool_calls(&mut messages);
        assert_valid(&messages);
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[2]["content"][1]["tool_use_id"], "c2");
        assert_eq!(messages[2]["content"][1]["is_error"], true);
        assert_eq!(conversation.messages.len(), 2, "live history untouched");
    }

    #[test]
    fn repairs_a_history_already_broken_by_recovery() {
        // Saved mid-round by an older version, then recovery appended text.
        let mut conversation = Conversation::default();
        conversation.push_user_text("Build it");
        conversation.messages.push(assistant_calling(&["c1"]));
        conversation.push_user_text("[Muon] The app closed…");
        close_unanswered_tool_calls(&mut conversation.messages);
        assert_valid(&conversation.messages);
        let content = &conversation.messages[2]["content"];
        assert_eq!(content[0]["type"], "tool_result");
        assert_eq!(content[1]["type"], "text");
        assert_eq!(conversation.messages.len(), 3);
    }

    #[test]
    fn retiring_stops_turns_and_side_work_for_good() {
        let (agent, _messages) = thread_agent();
        agent.queue_message("one", None).unwrap();
        let turn = agent.start_turn();
        let chat = agent.side_token();
        agent.retire();
        assert!(turn.is_cancelled() && chat.is_cancelled());
        assert!(agent.side_token().is_cancelled());
        agent.queue_message("two", None).unwrap();
        assert!(agent.start_turn().is_cancelled(), "no turn runs after");
    }

    #[test]
    fn a_stop_ends_side_work_but_not_the_next() {
        let (agent, _messages) = thread_agent();
        let chat = agent.side_token();
        agent.cancel();
        assert!(chat.is_cancelled());
        assert!(!agent.side_token().is_cancelled());
    }
}
