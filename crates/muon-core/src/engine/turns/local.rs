//! The [`TurnHost`] of a turn on this engine's own project: today's
//! behaviour behind the seam (docs/multiplayer/plan.md, R6).
//!
//! It builds the context (the agent's system prompt and tools, and its
//! history with notes and steering delivered), runs each tool call with its
//! hooks, permission check and approval, and records steps, results and
//! usage. The loop calls the model; this side never does. A Chamber host
//! serves a member's remote turn through the same methods (WP4), with the
//! member as its loop owner.

mod calls;

use std::future::Future;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub(crate) use self::calls::{PendingCall, decide, finish_call, tool_result};
use super::{
    PauseReason, ReplyEnd, Step, StreamDelta, ToolCallRequest, ToolCallResult, TurnContext,
    TurnEnd, TurnHost, append_step, is_marker,
};
use crate::engine::Inner;
use crate::engine::agent::{Agent, Conversation, UserMessage};
use crate::engine::emitter::LOOP;
use crate::engine::hook_points::StopGate;
use crate::engine::multiplayer::{self, as_author};
use crate::engine::tasks::upkeep::Upkeep;
use crate::engine::{
    api_errors, ask, collapse, delegate, external, mcp_add, memory, problems, schedule, scout,
    suggest_layout, tasks, widgets,
};
use crate::hooks::Hooks;
use crate::image_fit;
use crate::preferences::keys;
use crate::protocol::{AgentEvent, AgentKind, MemberId, StreamedKind, Usage};
use crate::provider::RejectedBlock;
use crate::skills;
use crate::tools::ToolOutput;

/// One run of an agent's loop (a thread's turn or a subagent's run) on
/// this engine.
pub(crate) struct LocalTurnHost {
    inner: Arc<Inner>,
    agent: Arc<Agent>,
    cancel: CancellationToken,
    /// Whose Muon calls the model, when it isn't this engine's own loop.
    loop_owner: Option<MemberId>,
    state: Mutex<RunState>,
    /// Stop hooks for this run; apart from `state` because it awaits.
    stop_gate: tokio::sync::Mutex<StopGate>,
}

#[derive(Default)]
struct RunState {
    /// The first context of a run is its start.
    started: bool,
    /// The hooks in effect at the latest step.
    hooks: Hooks,
    upkeep: Upkeep,
    /// The order of the latest step's tool calls, and the results that came
    /// in so far, which join the history together as one message.
    calls: Vec<String>,
    results: Vec<(String, Value)>,
    /// An empty reply after tool results was nudged once this run.
    nudged: bool,
}

/// The nudge after an empty reply right after tool results.
const EMPTY_REPLY_NOTE: &str =
    "[Muon] Your last reply was empty. Continue the task, or say briefly why you're done.";

impl LocalTurnHost {
    /// A host for one run of `agent`, stopped by `cancel`.
    pub(crate) fn new(inner: &Arc<Inner>, agent: &Arc<Agent>, cancel: CancellationToken) -> Self {
        Self {
            inner: inner.clone(),
            agent: agent.clone(),
            cancel,
            loop_owner: None,
            state: Mutex::default(),
            stop_gate: tokio::sync::Mutex::default(),
        }
    }

    /// The same host, for a turn `member`'s Muon runs (protocol §9.3): what
    /// its steps and calls record carries `Envelope.loop`, and the turn is
    /// shared-input unless they're the owner.
    // Remote turns (WP4's `serve`) build their hosts with it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn with_loop_owner(mut self, member: MemberId) -> Self {
        self.inner.set_loop_owner(&self.agent.info.root_id, &member);
        self.loop_owner = Some(member);
        self
    }

    /// Run `work` as part of the loop owner's step.
    async fn in_loop<F: Future>(&self, work: F) -> F::Output {
        match &self.loop_owner {
            Some(member) => LOOP.scope(member.clone(), work).await,
            None => work.await,
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, RunState> {
        self.state.lock().expect("turn state lock")
    }

    /// Record a step: its usage (charged to whoever pays, in `host` mode),
    /// and the reply or marker in the history.
    async fn record_step(&self, step: Step) {
        let (inner, agent) = (&self.inner, &self.agent);
        let marker = is_marker(&step.content);
        if !marker || step.usage != Usage::default() {
            agent.add_usage(&inner.emitter, &step.usage);
            inner.charge(agent, &step.model, &step.usage);
        }
        if marker {
            append_step(&mut agent.conversation.lock().await.messages, step.content);
            return;
        }
        agent.reads.next_step();
        // A refused reply counts its usage but never joins the history.
        if step.content.is_empty() {
            return;
        }
        let calls: Vec<PendingCall> = step
            .content
            .iter()
            .filter(|block| block["type"] == "tool_use")
            .map(|block| PendingCall {
                id: block["id"].as_str().unwrap_or_default().to_owned(),
                name: block["name"].as_str().unwrap_or_default().to_owned(),
                input: block["input"].clone(),
            })
            .collect();
        append_step(&mut agent.conversation.lock().await.messages, step.content);
        if !calls.is_empty() {
            let mut state = self.state();
            state.calls = calls.iter().map(|call| call.id.clone()).collect();
            state.upkeep.after_calls(inner, agent, &calls);
        }
    }

    /// The results of the latest step's calls join the history, in the
    /// order of the calls, then the thread is saved, so quitting mid-turn
    /// loses nothing. The save is written beside the next request, which
    /// takes far longer, rather than holding it up.
    async fn flush_results(&self) {
        let blocks = {
            let mut state = self.state();
            if state.results.is_empty() {
                return;
            }
            let mut results = std::mem::take(&mut state.results);
            let order = std::mem::take(&mut state.calls);
            results.sort_by_key(|(id, _)| order.iter().position(|o| o == id));
            results.into_iter().map(|(_, block)| block).collect()
        };
        let results = image_fit::fit_new_blocks(blocks).await;
        self.agent
            .conversation
            .lock()
            .await
            .messages
            .push(json!({ "role": "user", "content": results }));
        if self.agent.inbox().is_some() {
            self.inner.save_in_background(&self.agent).await;
        } else if self.agent.info.kind == AgentKind::Subagent {
            let status = self.agent.status();
            self.inner.save_subagent(&self.agent, status, None).await;
        }
    }

    fn record_result(&self, call_id: &str, output: &ToolOutput) {
        let block = tool_result(call_id, output);
        self.state().results.push((call_id.to_owned(), block));
    }

    /// Messages sent mid-turn join the conversation at this step, unless a
    /// hook blocks them.
    async fn deliver_steering(&self) {
        let (inner, agent) = (&self.inner, &self.agent);
        for (message_id, message) in agent.take_steering() {
            let (mut message, notes) = match inner.before_steering(agent, message).await {
                Ok(prepared) => prepared,
                Err(reason) => {
                    agent.emit(&inner.emitter, AgentEvent::MessageDelivered { message_id });
                    let message = format!("A hook blocked this message: {reason}");
                    agent.emit(&inner.emitter, AgentEvent::Notice { message });
                    continue;
                }
            };
            let (turn, skills) = {
                let mut conversation = agent.conversation.lock().await;
                let skills = push_message(inner, agent, &mut conversation, &mut message);
                for note in &notes {
                    conversation.push_user_text(note);
                }
                (conversation.next_turn(), skills)
            };
            let delivered = AgentEvent::MessageDelivered { message_id };
            as_author(message.by.as_ref(), || {
                agent.emit(&inner.emitter, delivered)
            });
            emit_user_message(inner, agent, turn, message, skills);
        }
    }
}

/// Add a person's message to the history as the model sees it: fenced
/// with its author in a project with people, else plain. Each skill it
/// starts with `/name` follows with its instructions, as in Claude Code;
/// returns their names.
pub(crate) fn push_message(
    inner: &Inner,
    agent: &Agent,
    conversation: &mut Conversation,
    message: &mut UserMessage,
) -> Vec<String> {
    let project = &agent.info.project_id;
    match inner.fenced(project, message.by.as_ref(), &message.text) {
        Some(fenced) => {
            let plain = std::mem::replace(&mut message.text, fenced);
            conversation.push_user_message(message);
            message.text = plain;
        }
        None => conversation.push_user_message(message),
    }
    // A skill made a moment ago may not be in the agent's book yet.
    inner.refresh_skills(agent);
    let skills = agent.tools.skills().map(|book| book.skills());
    let started = skills::invocations(&message.text, skills.as_deref().unwrap_or_default());
    for invocation in &started {
        conversation.push_user_text(&invocation.note());
    }
    started.iter().map(|i| i.skill.name.clone()).collect()
}

/// The UI's copy of a user message: its text, where its files were saved
/// (not their bytes) and the skills it started, by whoever sent it.
pub(crate) fn emit_user_message(
    inner: &Inner,
    agent: &Agent,
    turn: u32,
    message: UserMessage,
    skills: Vec<String>,
) {
    let UserMessage {
        text, attached, by, ..
    } = message;
    let event = AgentEvent::UserMessage {
        turn,
        mentions: inner.mentions(&agent.info.project_id, &text),
        text,
        attachments: attached.attachments,
        skills,
    };
    as_author(by.as_ref(), || agent.emit(&inner.emitter, event));
}

#[async_trait]
impl TurnHost for LocalTurnHost {
    async fn context(&self, after: Option<u64>) -> Result<TurnContext> {
        let (inner, agent) = (&self.inner, &self.agent);
        // A turn whose payer is past their budget waits here, between steps.
        inner.wait_for_budget(agent, &self.cancel).await;
        let turn_start = !std::mem::replace(&mut self.state().started, true);
        if turn_start && memory::offered(agent) {
            // Hand edits to the memory files reach running threads as notes.
            inner.notice_memory_edits(&agent.info.project_id);
        }
        if turn_start {
            // Skill folders made since Muon last looked are watched from now on.
            inner.watch_skills();
            agent.clock.lock().expect("clock lock").start();
        }
        self.flush_results().await;
        // A long turn hears how long it has run, after its tool results.
        let elapsed = agent.clock.lock().expect("clock lock").note();
        if let Some(note) = elapsed {
            agent.conversation.lock().await.push_user_text(&note);
        }
        {
            let mut conversation = agent.conversation.lock().await;
            if let Some(intro) = inner.roster_intro(agent, &conversation.messages) {
                conversation.push_user_text(&intro);
            }
        }
        // Skills added, changed or turned off since its last step.
        inner.refresh_skills(agent);
        // Notes left for this agent (e.g. the user talked to one of its subagents)
        // join the latest user message, after any tool results.
        for note in inner.take_notes(agent) {
            agent.conversation.lock().await.push_user_text(&note);
        }
        self.deliver_steering().await;
        inner.load_mcp_tools(agent, turn_start).await;
        inner.note_provider_tools(agent).await;
        self.state().hooks = inner.hooks_for(agent);
        let mut tools = tool_definitions(inner, agent);
        if problems::offered(agent).await {
            tools.push(problems::definition());
        }
        let conversation = agent.conversation.lock().await;
        let messages = &conversation.messages;
        let from = after.map_or(0, |at| (at as usize).min(messages.len()));
        Ok(TurnContext {
            system: agent.system_prompt.clone(),
            tools,
            history: messages[from..].to_vec(),
            at: messages.len() as u64,
        })
    }

    async fn tool_call(&self, call: ToolCallRequest) -> Result<ToolCallResult> {
        let hooks = self.state().hooks.clone();
        let call_id = call.call_id.clone();
        let pending = PendingCall {
            id: call.call_id,
            name: call.name,
            input: call.input,
        };
        let run = calls::execute_call(&self.inner, &self.agent, &hooks, pending, &self.cancel);
        let output = self.in_loop(run).await;
        self.record_result(&call_id, &output);
        let content = tool_result(&call_id, &output)["content"].take();
        Ok(ToolCallResult {
            ok: output.ok,
            content,
            summary: output.summary,
        })
    }

    async fn refuse_call(&self, call_id: &str, error: &str) -> Result<()> {
        self.record_result(call_id, &ToolOutput::error(error));
        Ok(())
    }

    async fn step(&self, step: Step) -> Result<()> {
        self.in_loop(self.record_step(step)).await;
        Ok(())
    }

    fn stream(&self, delta: StreamDelta) {
        let event = match delta.kind {
            StreamedKind::Text => AgentEvent::TextDelta { text: delta.text },
            StreamedKind::Thinking => AgentEvent::ThinkingDelta { text: delta.text },
        };
        self.agent.emit(&self.inner.emitter, event);
    }

    async fn goes_on(&self, reply: ReplyEnd) -> Result<bool> {
        let (inner, agent) = (&self.inner, &self.agent);
        // The user said something while it was answering: keep going so it's heard.
        if agent.has_steering() {
            return Ok(true);
        }
        match reply {
            ReplyEnd::CutOff => return Ok(false),
            // Once a run: a second empty reply means it's done.
            ReplyEnd::Empty if !std::mem::replace(&mut self.state().nudged, true) => {
                inner.leave_note(&agent.info.id, EMPTY_REPLY_NOTE.to_owned());
                return Ok(true);
            }
            _ => {}
        }
        // One nudge to settle a task left in progress, then the stop
        // hooks (which may run tests) on the settled work; then the turn ends.
        if self.state().upkeep.remind_at_turn_end(inner, agent) {
            return Ok(true);
        }
        let hooks = self.state().hooks.clone();
        let mut gate = self.stop_gate.lock().await;
        Ok(gate.keeps_working(inner, agent, &hooks).await)
    }

    async fn refused(
        &self,
        error: &str,
        rejected: Option<RejectedBlock>,
        sent: usize,
    ) -> Result<bool> {
        let (inner, agent) = (&self.inner, &self.agent);
        if let Some(rejected) = rejected
            && api_errors::feed_back(inner, agent, &rejected, sent).await
        {
            return Ok(true);
        }
        api_errors::note_failure(inner, agent, error);
        Ok(false)
    }

    async fn pause(&self, _reason: PauseReason) -> Result<()> {
        // A local turn has no lease to give back; stopping it is cancelling it.
        Ok(())
    }

    async fn end(&self, _end: TurnEnd) -> Result<()> {
        // Results of calls that finished as the turn stopped are kept.
        self.flush_results().await;
        Ok(())
    }
}

/// The tools `agent` is offered at this step.
fn tool_definitions(inner: &Inner, agent: &Agent) -> Vec<Value> {
    let prefs = inner.prefs();
    let mut definitions = agent.tools.definitions(prefs.bool(keys::EFFICIENT_READS));
    if agent.own_tools_only {
        return definitions;
    }
    if delegate::can_delegate(inner, agent) {
        definitions.push(delegate::definition(prefs.bool(keys::SMART_MODELS)));
        definitions.push(delegate::list_definition());
    }
    if scout::offered(inner, agent, &prefs) {
        definitions.push(scout::definition());
    }
    // Context agents run unattended, so they never stop to ask, keep a plan or tidy their transcript.
    if agent.info.kind != AgentKind::Context {
        let ask = ask::definition();
        definitions.push(match inner.project_with_people(&agent.info.project_id) {
            Some(_) => multiplayer::with_addressees(ask),
            None => ask,
        });
        definitions.push(widgets::definition());
        definitions.push(tasks::definition());
        definitions.push(collapse::definition());
    }
    // Offered only when some external agent may be asked (docs/external-agents.md §9).
    if let Some(definition) = external::tool::definition(inner, agent) {
        definitions.push(definition);
    }
    if schedule::offered(agent) {
        definitions.push(schedule::definition());
        definitions.push(schedule::reminder_definition());
        definitions.push(schedule::list_definition());
    }
    if mcp_add::offered(agent) {
        definitions.push(mcp_add::definition());
    }
    if memory::offered(agent) {
        definitions.extend(memory::definitions());
    }
    if suggest_layout::offered(agent, &prefs) {
        definitions.push(suggest_layout::definition(inner, agent));
    }
    definitions
}
