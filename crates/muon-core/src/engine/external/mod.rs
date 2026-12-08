//! External agents in threads (docs/external-agents.md): finding mentions,
//! asking before sharing, sending the conversation over A2A, streaming the
//! reply into the thread, and telling the thread's agent what was said.

mod a2a;
mod auth;
mod discovery;
mod fence;
mod files;
mod mentions;
mod paths;
mod share;
pub(super) mod tool;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow, bail};
use serde_json::json;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use self::files::FileAnswer;
use self::share::Trigger;
use super::agent::{Agent, UserMessage};
use super::{Engine, Inner, new_id};
use crate::extensions::external_agents::{self, ExternalAgentSpec, ExternalAuth};
use crate::pending::Pending;
use crate::protocol::{
    AgentContact, AgentContactPolicy, AgentEvent, AgentId, AgentQuestion, Attachment, EngineEvent,
    Envelope, ExternalAgentSummary, ExternalAuthStatus, ExternalReplyStatus, FileAccess, Initiator,
    MessageMode, Participant, ParticipantKind, ProjectId, ReceivedFile, SharedFile,
};

/// File requests answered per reply; more end the exchange.
const MAX_FILE_ROUNDS: usize = 3;

/// What lives only for this session: each agent's endpoint, once its card
/// was read, a way to stop each thread's replies that run outside a turn,
/// file requests waiting for the user, each thread's agent-started calls
/// this turn, and agent cards (read from disk once, and found for "Add").
pub(super) struct ExternalRuntime {
    endpoints: Mutex<HashMap<String, a2a::Endpoint>>,
    tokens: Mutex<HashMap<AgentId, CancellationToken>>,
    file_requests: Pending<FileAnswer>,
    agent_calls: Mutex<HashMap<AgentId, tool::TurnCalls>>,
    cards: discovery::Memo,
    /// Cards found by `discover_external_agent`, by card URL, until added.
    discovered: Mutex<HashMap<String, discovery::CachedCard>>,
}

impl Default for ExternalRuntime {
    fn default() -> Self {
        Self {
            endpoints: Mutex::default(),
            tokens: Mutex::default(),
            file_requests: files::requests(),
            agent_calls: Mutex::default(),
            cards: Mutex::default(),
            discovered: Mutex::default(),
        }
    }
}

impl ExternalRuntime {
    fn token(&self, thread: &AgentId) -> CancellationToken {
        let mut tokens = self.tokens.lock().expect("tokens lock");
        let token = tokens.entry(thread.clone()).or_default();
        if token.is_cancelled() {
            *token = CancellationToken::new();
        }
        token.clone()
    }

    /// Stop the thread's replies that aren't part of a turn.
    pub(super) fn cancel(&self, thread: &str) {
        if let Some(token) = self.tokens.lock().expect("tokens lock").remove(thread) {
            token.cancel();
        }
    }

    fn endpoint(&self, id: &str) -> Option<a2a::Endpoint> {
        self.endpoints
            .lock()
            .expect("endpoints lock")
            .get(id)
            .cloned()
    }

    fn remember(&self, id: &str, endpoint: Option<a2a::Endpoint>) {
        let mut endpoints = self.endpoints.lock().expect("endpoints lock");
        match endpoint {
            Some(endpoint) => endpoints.insert(id.to_owned(), endpoint),
            None => endpoints.remove(id),
        };
    }
}

/// Who a user message goes to, once it mentions an external agent.
#[derive(Debug)]
pub(super) struct Routing {
    /// In the order mentioned.
    externals: Vec<ExternalAgentSpec>,
    /// `@agent` was mentioned too: the thread's agent answers after them.
    thread_agent: bool,
    /// Mentioned agents that haven't joined the thread yet (and may, per `share_with`).
    joining: Vec<Participant>,
}

impl Inner {
    /// Every external agent the user can mention in `project`: those of its
    /// active extensions, and the user's own `~/.muon/agents` files, which
    /// win a clash of names.
    fn external_agents(&self, project: Option<&ProjectId>) -> Vec<ExternalAgentSpec> {
        let mut agents = self
            .extensions()
            .effective(project)
            .external_agents()
            .to_vec();
        let own = external_agents::from_folder(&self.store.agents_dir());
        agents.retain(|a| {
            !own.iter()
                .any(|o| o.id == a.id || o.name.eq_ignore_ascii_case(&a.name))
        });
        agents.extend(own);
        // What the declaration leaves out, its card may say.
        for agent in &mut agents {
            if agent.icon.is_none() {
                agent.icon = self.card_icon(&agent.id);
            }
            if agent.description.is_empty() {
                agent.description = self.card_description(&agent.id).unwrap_or_default();
            }
        }
        agents
    }

    /// Ids of the agents turned off in Settings: they stay listed, but can't
    /// be mentioned until turned back on.
    fn disabled_external_agents(&self) -> Vec<String> {
        self.prefs()
            .strings(crate::preferences::keys::DISABLED_EXTERNAL_AGENTS)
    }

    /// Whether the thread's agent may ask `agent` on its own in `project` (§9).
    fn contact_policy(&self, project: &ProjectId, agent: &ExternalAgentSpec) -> AgentContactPolicy {
        crate::permissions::contact_policy(
            agent.agent_initiated,
            &self.store.rules(project),
            &agent.id,
        )
    }

    /// `None` when `text` mentions no external agent. Fails when it mentions
    /// one that hasn't joined `thread` and isn't in `share_with` (the user
    /// hasn't agreed to share with it), or carries files only for agents
    /// whose file access is Never. `project` is `None` for a project that
    /// doesn't exist yet: the agents available everywhere apply.
    pub(super) fn plan_mentions(
        &self,
        project: Option<&ProjectId>,
        thread: Option<&AgentId>,
        text: &str,
        has_attachments: bool,
        share_with: &[String],
    ) -> Result<Option<Routing>> {
        let agents = self.external_agents(project);
        let aliases: Vec<Vec<&str>> = agents
            .iter()
            .map(|a| vec![a.name.as_str(), a.short_id()])
            .collect();
        let found = mentions::parse(text, &aliases);
        if found.external.is_empty() {
            return Ok(None);
        }
        let externals: Vec<ExternalAgentSpec> =
            found.external.iter().map(|&i| agents[i].clone()).collect();
        let disabled = self.disabled_external_agents();
        if let Some(off) = externals.iter().find(|a| disabled.contains(&a.id)) {
            bail!(
                "{} is turned off. Turn it on in Settings → External agents to mention it.",
                off.name
            );
        }
        let refuse_files = |a: &ExternalAgentSpec| {
            let access = match project {
                Some(project) => self.file_policy(project, a).access,
                // A project that doesn't exist yet has no rules of its own.
                None => {
                    crate::permissions::file_policy(&a.files, &Default::default(), &a.id).access
                }
            };
            access == FileAccess::Never
        };
        if has_attachments && !found.thread_agent && externals.iter().all(refuse_files) {
            bail!(
                "{} doesn't take files (its file access is Never). Remove them, or mention @{} to send them to the thread's agent.",
                names(&externals),
                mentions::THREAD_AGENT
            );
        }
        let joined = thread.map(|t| self.participants(t)).unwrap_or_default();
        let joining: Vec<Participant> = externals
            .iter()
            .filter(|a| !joined.iter().any(|p| p.id == a.id))
            .map(participant)
            .collect();
        if let Some(new) = joining.iter().find(|p| !share_with.contains(&p.id)) {
            bail!(
                "{} isn't in this thread yet. Muon asks before sharing the conversation with it.",
                new.name
            );
        }
        Ok(Some(Routing {
            externals,
            thread_agent: found.thread_agent,
            joining,
        }))
    }

    /// Send a message that mentions external agents (see [`Routing`]).
    pub(super) fn dispatch_mentions(
        self: &Arc<Self>,
        thread: &Arc<Agent>,
        routing: Routing,
        mut message: UserMessage,
    ) -> Result<()> {
        for participant in routing.joining {
            thread.emit(&self.emitter, AgentEvent::ParticipantJoined { participant });
        }
        if routing.thread_agent {
            message.ask_first = routing.externals;
            // Never steered: the agents answer before the thread's agent starts.
            return self.deliver(thread, message, MessageMode::Queue).map(drop);
        }
        let message_id = new_id("m");
        let to = routing.externals.iter().map(|a| a.id.clone()).collect();
        let text = message.text;
        let attachments = message.attached.attachments;
        let event = AgentEvent::MentionSent {
            message_id: message_id.clone(),
            text: text.clone(),
            to,
            attachments: attachments.clone(),
        };
        thread.emit(&self.emitter, event);
        let cancel = self.external.token(&thread.info.id);
        let (inner, thread) = (Arc::clone(self), Arc::clone(thread));
        tokio::spawn(async move {
            let mut asked = Some(format!(
                "[User, to {} (external agents in this thread; not to you)]: {text}",
                names(&routing.externals)
            ));
            for agent in &routing.externals {
                if cancel.is_cancelled() {
                    break;
                }
                let trigger = Trigger::Mention(message_id.clone());
                let question = Question::from_user(&text, &attachments);
                let answer = inner.ask(&thread, agent, question, trigger, &cancel).await;
                if !answer.answered() {
                    continue;
                }
                let note = match asked.take() {
                    Some(asked) => format!("{asked}\n\n{}", answer.note(agent)),
                    None => answer.note(agent),
                };
                inner.add_context_note(&thread, note).await;
            }
        });
        Ok(())
    }

    /// At the start of a turn whose message also mentioned external agents:
    /// they answer first, and their replies join the agent's history.
    pub(super) async fn answer_mentions_first(
        self: &Arc<Self>,
        thread: &Agent,
        turn: u32,
        text: &str,
        attachments: &[Attachment],
        agents: Vec<ExternalAgentSpec>,
        cancel: &CancellationToken,
    ) {
        for agent in &agents {
            if cancel.is_cancelled() {
                return;
            }
            let activity = format!("Asking {}", agent.name);
            thread.set_status(
                &self.emitter,
                crate::protocol::AgentStatus::Working,
                Some(activity),
            );
            let question = Question::from_user(text, attachments);
            let answer = self
                .ask(thread, agent, question, Trigger::Turn(turn), cancel)
                .await;
            let note = match answer.answered() {
                true => answer.note(agent),
                false => format!(
                    "[Muon] {} (external agent) didn't answer; carry on without it.",
                    agent.name
                ),
            };
            thread.conversation.lock().await.push_user_text(&note);
        }
    }

    /// Ask one external agent and stream its reply into the thread. How it
    /// went, and what it answered.
    async fn ask(
        &self,
        thread: &Agent,
        agent: &ExternalAgentSpec,
        question: Question<'_>,
        trigger: Trigger,
        cancel: &CancellationToken,
    ) -> Answer {
        let message_id = new_id("x");
        let thread_id = thread.info.id.clone();
        // An agent's own question is in the thread as this reply's start, and
        // is sent on its own, like a user's message.
        let (trigger, initiated_by, asked) = match question.by {
            Asker::User => (trigger, None, None),
            Asker::Agent {
                id, shares_thread, ..
            } => (
                Trigger::Asked(message_id.clone()),
                Some(Initiator::Agent),
                Some(AgentQuestion {
                    agent_id: id.clone(),
                    text: question.text.to_owned(),
                    shares_thread,
                }),
            ),
        };
        thread.emit(
            &self.emitter,
            AgentEvent::ExternalReplyStarted {
                message_id: message_id.clone(),
                participant_id: agent.id.clone(),
                initiated_by,
                question: asked,
            },
        );
        let mut on_text = |update: a2a::TextUpdate| {
            self.emitter.engine_event(EngineEvent::ExternalDelta {
                thread_id: thread_id.clone(),
                message_id: message_id.clone(),
                text: update.text,
                replace: update.replace,
            });
        };
        let exchange = self
            .request(
                thread,
                agent,
                &message_id,
                question,
                &trigger,
                cancel,
                &mut on_text,
            )
            .await;
        let reply = exchange.reply;
        let (received, notes) = self.save_received(thread, agent, reply.files);
        let mut text = reply.text;
        for note in notes {
            text = format!("{text}\n\n({note})").trim_start().to_owned();
        }
        let answer = Answer {
            text: text.clone(),
            sent: exchange.sent,
            received: received.clone(),
            status: reply.status,
            error: reply.error.clone(),
        };
        thread.emit(
            &self.emitter,
            AgentEvent::ExternalMessage {
                message_id,
                participant_id: agent.id.clone(),
                text,
                status: reply.status,
                error: reply.error,
                context_id: reply.context_id,
                task_id: reply.task_id,
                files: received,
                initiated_by,
            },
        );
        answer
    }

    /// Send the question (with the files the user named), then answer the
    /// agent's file requests until it ends its reply.
    #[allow(clippy::too_many_arguments)]
    async fn request(
        &self,
        thread: &Agent,
        agent: &ExternalAgentSpec,
        message_id: &str,
        question: Question<'_>,
        trigger: &Trigger,
        cancel: &CancellationToken,
        on_text: &mut (dyn FnMut(a2a::TextUpdate) + Send),
    ) -> Exchange {
        let deadline = Instant::now() + agent.timeout;
        let failed = |error: String| {
            Exchange::from(a2a::Reply {
                text: String::new(),
                status: ExternalReplyStatus::Failed,
                error: Some(error),
                context_id: None,
                task_id: None,
                files: Vec::new(),
                file_request: None,
            })
        };
        let cancelled = || {
            Exchange::from(a2a::Reply {
                status: ExternalReplyStatus::Cancelled,
                error: None,
                ..failed(String::new()).reply
            })
        };
        let creds = match auth::credentials(agent, &self.store.config()) {
            Ok(creds) => creds,
            Err(missing) => return failed(missing),
        };
        let headers = creds.headers.clone();
        let endpoint = match self.external.endpoint(&agent.id) {
            Some(endpoint) => endpoint,
            None => {
                let found = tokio::select! {
                    found = self.agent_endpoint(agent, &creds, false) => found,
                    _ = cancel.cancelled() => return cancelled(),
                };
                match found {
                    // Known now, so the files sent below follow its card's input modes.
                    Ok(endpoint) => {
                        self.external.remember(&agent.id, Some(endpoint.clone()));
                        endpoint
                    }
                    Err(e) => return failed(e),
                }
            }
        };
        // Query credentials go on the URL used, never on the one remembered.
        let base_url = endpoint.url.clone();
        let mut endpoint = a2a::Endpoint {
            url: creds.apply_to(&endpoint.url),
            ..endpoint
        };
        let shares_thread = match question.by {
            Asker::User => true,
            Asker::Agent { shares_thread, .. } => shares_thread,
        };
        let (context, previous) = self.emitter.read(|events| {
            let participants = participants_in(events, &thread.info.id);
            let previous = last_reply(events, &thread.info.id, &agent.id);
            let since = match agent.share {
                crate::protocol::ShareMode::Full => None,
                crate::protocol::ShareMode::SinceLastMention => previous.as_ref().map(|p| p.seq),
            };
            let context = shares_thread
                .then(|| {
                    share::context(
                        events,
                        &thread.info.id,
                        &thread.title(),
                        &participants,
                        trigger,
                        since,
                    )
                })
                .flatten();
            (context, previous)
        });
        let metadata = json!({ "muon": {
            "thread": { "id": thread.info.id, "title": thread.title() },
            "participants": self.participants(&thread.info.id).iter()
                .map(|p| json!({ "id": p.id, "kind": p.kind, "name": p.name }))
                .collect::<Vec<_>>(),
            "share": agent.share,
            // Muon answers `muonFileRequest`s (docs/external-agents.md §8).
            "fileRequests": self.file_policy(&thread.info.project_id, agent).access != FileAccess::Never,
        }});
        let outbound = match question.by {
            Asker::User => {
                self.files_for_message(
                    thread,
                    agent,
                    message_id,
                    question.text,
                    question.attachments,
                    cancel,
                )
                .await
            }
            Asker::Agent { paths, .. } => {
                self.files_for_agent(thread, agent, message_id, paths, cancel)
                    .await
            }
        };
        if cancel.is_cancelled() {
            return cancelled();
        }
        self.record_sent(thread, agent, message_id, &outbound);
        let mut sent = outbound.sent.clone();
        let note = outbound.note();
        let message = a2a::Outgoing {
            context: context.as_deref(),
            files_note: note.as_deref(),
            text: question.text,
            text_kind: None,
            data: None,
            files: &outbound.parts,
            context_id: previous.as_ref().and_then(|p| p.context_id.as_deref()),
            task_id: previous.as_ref().and_then(|p| p.open_task.as_deref()),
            metadata: metadata.clone(),
        };
        let (mut reply, learned) =
            a2a::send(&endpoint, &headers, &message, deadline, cancel, on_text).await;
        if let Some(learned) = learned {
            endpoint = learned;
        }
        let mut files = std::mem::take(&mut reply.files);
        for _ in 0..MAX_FILE_ROUNDS {
            let Some(request) = reply.file_request.take() else {
                break;
            };
            let outbound = self
                .files_for_request(thread, agent, message_id, &request, cancel)
                .await;
            if cancel.is_cancelled() {
                return Exchange {
                    sent,
                    ..cancelled()
                };
            }
            self.record_sent(thread, agent, message_id, &outbound);
            sent.extend(outbound.sent.iter().cloned());
            let (summary, data) = outbound.response();
            let message = a2a::Outgoing {
                context: None,
                files_note: None,
                text: &summary,
                text_kind: Some("fileResponse"),
                data: Some(data),
                files: &outbound.parts,
                context_id: reply.context_id.as_deref(),
                task_id: reply.task_id.as_deref(),
                metadata: metadata.clone(),
            };
            // The reply so far stays; what comes next is added below it.
            let before = reply.text.clone();
            let mut so_far = String::new();
            let mut continued = |update: a2a::TextUpdate| {
                match update.replace {
                    true => so_far = update.text,
                    false => so_far.push_str(&update.text),
                }
                on_text(a2a::TextUpdate {
                    text: joined(&before, &so_far),
                    replace: true,
                });
            };
            let (next, _) = a2a::send(
                &endpoint,
                &headers,
                &message,
                deadline,
                cancel,
                &mut continued,
            )
            .await;
            let text = joined(&before, &next.text);
            reply = a2a::Reply {
                text,
                context_id: next.context_id.clone().or(reply.context_id),
                task_id: next.task_id.clone().or(reply.task_id),
                ..next
            };
            files.append(&mut reply.files);
        }
        if reply.file_request.is_some() {
            reply.text = joined(
                &reply.text,
                &format!(
                    "(It asked for more files; Muon answers {MAX_FILE_ROUNDS} requests per reply.)"
                ),
            );
        }
        reply.files = files;
        // A failure reads the card again next time: the agent may have moved.
        let failed = reply.status == ExternalReplyStatus::Failed;
        let remembered = a2a::Endpoint {
            url: base_url,
            ..endpoint.clone()
        };
        self.external
            .remember(&agent.id, (!failed).then_some(remembered));
        if reply.status == ExternalReplyStatus::Cancelled
            && let Some(task) = reply.task_id.clone()
        {
            tokio::spawn(async move { a2a::cancel_task(&endpoint, &headers, &task).await });
        }
        Exchange { reply, sent }
    }

    /// Tell the thread's agent what an external agent said: right away when
    /// it's idle, or at its next step (keeping tool calls and results paired).
    async fn add_context_note(&self, thread: &Agent, note: String) {
        {
            let mut conversation = thread.conversation.lock().await;
            if thread.status().is_active() {
                drop(conversation);
                self.leave_note(&thread.info.id, note);
                return;
            }
            conversation.push_user_text(&note);
        }
        self.save(thread).await;
    }

    /// Who the thread is shared with now, in the order they joined.
    fn participants(&self, thread: &AgentId) -> Vec<Participant> {
        self.emitter.read(|events| participants_in(events, thread))
    }

    /// Replies that were streaming when Muon closed end as interrupted.
    pub(super) fn close_interrupted_replies(&self) {
        let open: Vec<(AgentId, String, String)> = self.emitter.read(|events| {
            let mut open: Vec<(AgentId, String, String)> = Vec::new();
            for e in events {
                match &e.event {
                    AgentEvent::ExternalReplyStarted {
                        message_id,
                        participant_id,
                        ..
                    } => open.push((
                        e.agent_id.clone(),
                        message_id.clone(),
                        participant_id.clone(),
                    )),
                    AgentEvent::ExternalMessage { message_id, .. } => {
                        open.retain(|(_, id, _)| id != message_id)
                    }
                    _ => {}
                }
            }
            open
        });
        for (thread, message_id, participant_id) in open {
            let event = AgentEvent::ExternalMessage {
                message_id,
                participant_id,
                text: String::new(),
                status: ExternalReplyStatus::Interrupted,
                error: None,
                context_id: None,
                task_id: None,
                files: Vec::new(),
                initiated_by: None,
            };
            self.emitter.emit(&thread, &thread, event);
        }
    }
}

impl Engine {
    /// External agents that can be mentioned in `project_id` (or anywhere).
    /// With a project, `files` is the agent's file access there; without
    /// one, what it declares.
    pub fn external_agents(&self, project_id: Option<&str>) -> Vec<ExternalAgentSummary> {
        let project = project_id.map(str::to_owned);
        let config = self.inner.store.config();
        let disabled = self.inner.disabled_external_agents();
        let rules = project
            .as_ref()
            .map(|p| self.inner.store.rules(p))
            .unwrap_or_default();
        self.inner
            .external_agents(project.as_ref())
            .iter()
            .map(|agent| ExternalAgentSummary {
                id: agent.id.clone(),
                name: agent.name.clone(),
                icon: agent.icon.clone(),
                color: agent.color.clone(),
                description: agent.description.clone(),
                source: agent.source(),
                url: agent
                    .url
                    .clone()
                    .or(agent.card_url.clone())
                    .unwrap_or_default(),
                share: agent.share,
                extension_id: agent.extension_id.clone(),
                auth: match (&agent.auth, auth::credentials(agent, &config)) {
                    (ExternalAuth::None, _) => ExternalAuthStatus::None,
                    (_, Ok(_)) => ExternalAuthStatus::Ready,
                    (_, Err(_)) => ExternalAuthStatus::Missing,
                },
                takes_token: auth::takes_saved_secret(&agent.auth),
                credential: auth::secret_label(&agent.auth),
                files: crate::permissions::file_policy(&agent.files, &rules, &agent.id),
                agent_initiated: crate::permissions::contact_policy(
                    agent.agent_initiated,
                    &rules,
                    &agent.id,
                ),
                enabled: !disabled.contains(&agent.id),
                file: agent
                    .file
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned()),
                card: self.inner.card_info(agent),
            })
            .collect()
    }

    /// Stop sharing a thread with a participant. Mentioning it again asks again.
    pub fn remove_participant(&self, agent_id: &str, participant_id: &str) -> Result<()> {
        let thread = self.inner.thread_of(agent_id)?;
        if !self
            .inner
            .participants(&thread.info.id)
            .iter()
            .any(|p| p.id == participant_id)
        {
            bail!("This thread isn't shared with {participant_id}");
        }
        self.inner.external.cancel(&thread.info.id);
        let participant_id = participant_id.to_owned();
        thread.emit(
            &self.inner.emitter,
            AgentEvent::ParticipantLeft { participant_id },
        );
        Ok(())
    }

    /// Set whether the thread's agent may ask an external agent on its own in
    /// a project; `None` goes back to what the agent declares.
    pub fn set_external_agent_contact(
        &self,
        project_id: &str,
        agent_id: &str,
        contact: Option<AgentContact>,
    ) -> Result<()> {
        let project = self.inner.project(project_id)?;
        if !self
            .inner
            .external_agents(Some(&project.id))
            .iter()
            .any(|a| a.id == agent_id)
        {
            bail!("No external agent {agent_id}");
        }
        self.inner.store.update_rules(&project.id, |rules| {
            crate::permissions::set_contact_rule(rules, agent_id, contact)
        })
    }

    /// Save (or with `None`, forget) the bearer token of an external agent
    /// whose declaration leaves it to the user. Kept in `config.json`.
    pub fn set_external_agent_token(&self, id: &str, token: Option<&str>) -> Result<()> {
        let agent = self
            .inner
            .external_agents(None)
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| anyhow!("No external agent {id}"))?;
        if !auth::takes_saved_secret(&agent.auth) {
            bail!("{} doesn't use a saved token", agent.name);
        }
        let token = token.map(str::trim).filter(|t| !t.is_empty());
        self.inner.store.update_config(|config| match token {
            Some(token) => config.api_keys.insert(agent.token_key(), token.to_owned()),
            None => config.api_keys.remove(&agent.token_key()),
        })?;
        Ok(())
    }
}

fn participant(agent: &ExternalAgentSpec) -> Participant {
    Participant {
        id: agent.id.clone(),
        kind: ParticipantKind::External,
        name: agent.name.clone(),
        icon: agent.icon.clone(),
        color: agent.color.clone(),
        source: agent.source(),
        extension_id: agent.extension_id.clone(),
    }
}

fn participants_in(events: &[Envelope], thread: &str) -> Vec<Participant> {
    let mut joined: Vec<Participant> = Vec::new();
    for e in events.iter().filter(|e| e.agent_id == thread) {
        match &e.event {
            AgentEvent::ParticipantJoined { participant } => {
                joined.retain(|p| p.id != participant.id);
                joined.push(participant.clone());
            }
            AgentEvent::ParticipantLeft { participant_id } => {
                joined.retain(|p| &p.id != participant_id)
            }
            _ => {}
        }
    }
    joined
}

/// An agent's last finished reply in a thread.
struct LastReply {
    seq: u64,
    context_id: Option<String>,
    /// Its task, when it ended asking for input.
    open_task: Option<String>,
}

fn last_reply(events: &[Envelope], thread: &str, participant: &str) -> Option<LastReply> {
    events
        .iter()
        .rev()
        .filter(|e| e.agent_id == thread)
        .find_map(|e| match &e.event {
            AgentEvent::ExternalMessage {
                participant_id,
                status,
                context_id,
                task_id,
                ..
            } if participant_id == participant
                && matches!(
                    status,
                    ExternalReplyStatus::Done | ExternalReplyStatus::InputRequired
                ) =>
            {
                Some(LastReply {
                    seq: e.seq,
                    context_id: context_id.clone(),
                    open_task: task_id
                        .clone()
                        .filter(|_| *status == ExternalReplyStatus::InputRequired),
                })
            }
            _ => None,
        })
}

fn names(agents: &[ExternalAgentSpec]) -> String {
    agents
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// What an external agent is asked, and by whom.
#[derive(Clone, Copy)]
pub(super) struct Question<'a> {
    text: &'a str,
    /// Files the user attached.
    attachments: &'a [Attachment],
    by: Asker<'a>,
}

impl<'a> Question<'a> {
    fn from_user(text: &'a str, attachments: &'a [Attachment]) -> Self {
        Self {
            text,
            attachments,
            by: Asker::User,
        }
    }
}

#[derive(Clone, Copy)]
enum Asker<'a> {
    /// A message that mentioned it.
    User,
    /// `ask_external_agent`, from the thread's agent or a subagent (§9).
    Agent {
        id: &'a AgentId,
        /// Paths and globs it named; they follow the file policy (§8).
        paths: &'a [String],
        /// False sends only the message, without the conversation.
        shares_thread: bool,
    },
}

/// How one exchange with an agent went, and the files that went to it.
struct Exchange {
    reply: a2a::Reply,
    sent: Vec<SharedFile>,
}

impl From<a2a::Reply> for Exchange {
    fn from(reply: a2a::Reply) -> Self {
        Self {
            reply,
            sent: Vec::new(),
        }
    }
}

/// How an agent's reply ended, and what it said.
struct Answer {
    text: String,
    sent: Vec<SharedFile>,
    received: Vec<ReceivedFile>,
    status: ExternalReplyStatus,
    error: Option<String>,
}

impl Answer {
    fn answered(&self) -> bool {
        matches!(
            self.status,
            ExternalReplyStatus::Done | ExternalReplyStatus::InputRequired
        )
    }

    /// What the thread's agent reads: the reply fenced as third-party data
    /// (see [`fence`]), then Muon's own notes on the files.
    fn note(&self, agent: &ExternalAgentSpec) -> String {
        let mut note = fence::fence(&agent.name, &agent.source(), self.text.trim());
        if !self.sent.is_empty() {
            let paths: Vec<&str> = self.sent.iter().map(|f| f.path.as_str()).collect();
            note.push_str(&format!(
                "\n(Muon sent {} these files: {})",
                agent.name,
                paths.join(", ")
            ));
        }
        if !self.received.is_empty() {
            let paths: Vec<&str> = self.received.iter().map(|f| f.path.as_str()).collect();
            note.push_str(&format!(
                "\n({} sent files, saved as artifacts: {})",
                agent.name,
                paths.join(", ")
            ));
        }
        note
    }
}

/// Two parts of a reply, a blank line apart.
fn joined(before: &str, after: &str) -> String {
    let (before, after) = (before.trim_end(), after.trim_start());
    match (before.is_empty(), after.is_empty()) {
        (true, _) => after.to_owned(),
        (_, true) => before.to_owned(),
        _ => format!("{before}\n\n{after}"),
    }
}
