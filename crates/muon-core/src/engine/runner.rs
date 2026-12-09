//! A thread's turn around the agent loop ([`agent_loop`]): hooks before it,
//! and after it the turn boundary, the checkpoint, auto-commit and the title.
//! The loop runs against the turn's [`TurnHost`]: [`LocalTurnHost`] for this
//! engine's own threads and subagents, or a Chamber host for a shared
//! project's remote turn (docs/multiplayer/plan.md, R6).

use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use super::Inner;
use super::agent::{Agent, UserMessage};
use super::loop_agent::EngineLoopAgent;
use super::turns::local::emit_user_message;
use super::turns::{self, LocalTurnHost, TurnHost};
use crate::git;
use crate::preferences::keys;
use crate::protocol::{AgentEvent, AgentKind, AgentStatus, MemberId, NotificationKind};

pub(crate) use muon_harness::LoopError;
// The tool modules reach the helpers for running a call here.
pub(crate) use super::turns::local::{PendingCall, decide, finish_call};

/// One user message on a thread, through to the model's final answer.
pub(crate) async fn run_thread_turn(inner: &Arc<Inner>, agent: &Arc<Agent>, message: UserMessage) {
    // A message to a thread in Done reopens it.
    if agent.conversation.lock().await.archived {
        inner.set_archived(agent, false, false).await;
    }
    let cancel = agent.start_turn();
    let by = message.by.clone();
    // Hooks may block the message, rewrite it or add context for the agent.
    let (mut message, notes) = match inner.before_turn(agent, message).await {
        Ok(prepared) => prepared,
        Err(reason) => {
            let message = format!("A hook blocked this message: {reason}");
            agent.emit(&inner.emitter, AgentEvent::Notice { message });
            agent.set_status(&inner.emitter, AgentStatus::Idle, None);
            queue_late_steering(agent);
            return;
        }
    };
    // External agents the message also mentioned answer first (docs/external-agents.md §4).
    let ask_first = std::mem::take(&mut message.ask_first);
    let asked = (!ask_first.is_empty())
        .then(|| (message.text.clone(), message.attached.attachments.clone()));
    inner.begin_turn(&agent.info.id, message.by.clone());
    let (turn, skills) = {
        let mut conversation = agent.conversation.lock().await;
        let skills =
            super::turns::local::push_message(inner, agent, &mut conversation, &mut message);
        for note in &notes {
            conversation.push_user_text(note);
        }
        (conversation.next_turn(), skills)
    };
    emit_user_message(inner, agent, turn, message, skills);
    if let Some((text, attachments)) = asked {
        inner
            .answer_mentions_first(agent, turn, &text, &attachments, ask_first, &cancel)
            .await;
    }

    complete_turn(inner, agent, turn, &cancel, by.as_ref()).await;
}

/// Run the last turn's failed step again ("Retry" on a failed turn): no new
/// message, the same turn. The history ends with what the model never
/// answered, so asking again picks up exactly there.
pub(crate) async fn retry_thread_turn(inner: &Arc<Inner>, agent: &Arc<Agent>) {
    let cancel = agent.start_turn();
    let turn = {
        let mut conversation = agent.conversation.lock().await;
        // Reopen the failed turn; it ends again with this run.
        if conversation.turn_ends.last() == Some(&conversation.messages.len()) {
            conversation.turn_ends.pop();
        }
        conversation.next_turn()
    };
    complete_turn(inner, agent, turn, &cancel, None).await;
}

/// The agent loop for a turn whose messages are in, and what follows it.
/// `by` sent the message; in a shared project their own Muon may run the
/// loop (docs/multiplayer/protocol.md §9.3).
async fn complete_turn(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    turn: u32,
    cancel: &CancellationToken,
    by: Option<&MemberId>,
) {
    let remote = turns::remote_author(inner, agent, by).await;
    let result = match &remote {
        Some(author) => turns::run_remote(inner, agent, turn, author, cancel).await,
        None => {
            let host = LocalTurnHost::new(inner, agent, cancel.clone());
            run_loop(inner, agent, &host, cancel).await
        }
    };
    match result {
        Ok(()) => {
            if agent.info.kind == AgentKind::Context {
                inner.save_built_context(agent).await;
            }
            inner.after_thread_turn(agent).await;
            // A title call would run on this host's keys.
            if remote.is_none() {
                inner.review_title(agent, turn);
            }
            agent.set_status(&inner.emitter, AgentStatus::Idle, None);
            inner.suggest_next_steps(agent, turn, remote.is_none());
            let message = format!("{} finished", agent.title());
            inner.notify_hooks(agent, NotificationKind::Finished, &message);
        }
        Err(LoopError::Cancelled) => agent.set_status(
            &inner.emitter,
            AgentStatus::Cancelled,
            Some("Stopped".into()),
        ),
        Err(error) => {
            let message = error.reason();
            agent.emit(
                &inner.emitter,
                AgentEvent::Notice {
                    message: message.clone(),
                },
            );
            agent.set_status(&inner.emitter, AgentStatus::Failed, Some(message));
        }
    }
    finish_turn(inner, agent, turn).await;
    inner.after_turn_merges(agent);
    if agent.info.kind == AgentKind::Context {
        inner.context_agent_ended(agent);
    }
    queue_late_steering(agent);
}

/// Steering that arrived just as the turn ended becomes the next turn. After
/// "interrupt now", it joins the promoted message's turn at its first step instead.
fn queue_late_steering(agent: &Agent) {
    if agent.has_promoted() {
        return;
    }
    for (message_id, message) in agent.take_steering() {
        if let Err(e) = agent.queue_message(message, Some(message_id)) {
            tracing::warn!("couldn't queue a late message: {e:#}");
        }
    }
}

/// Record the turn boundary, checkpoint the worktree, and save the thread.
async fn finish_turn(inner: &Inner, agent: &Agent, turn: u32) {
    // A deleted thread leaves nothing behind: no commit, checkpoint or save.
    if agent.is_retired() {
        return;
    }
    let mut conversation = agent.conversation.lock().await;
    let end = conversation.messages.len();
    conversation.turn_ends.push(end);
    let prefs = inner.prefs();
    if agent.info.branch.is_some() && prefs.bool(keys::AUTO_COMMIT) {
        commit_leftovers(inner, agent, turn).await;
    }
    if agent.info.branch.is_some() && prefs.bool(keys::CHECKPOINTS) {
        let ref_name = format!("refs/muon/{}/{turn}", agent.info.id);
        let message = format!("muon checkpoint: {} (turn {turn})", agent.title());
        match git::checkpoint(&agent.cwd(), &ref_name, &message).await {
            Ok(sha) => {
                conversation.checkpoints.insert(turn, sha.clone());
                agent.emit(&inner.emitter, AgentEvent::Checkpoint { turn, sha });
            }
            Err(e) => tracing::warn!("checkpoint failed: {e:#}"),
        }
    }
    let save = inner.store.thread_save(agent.to_record(&conversation));
    if let Err(e) = inner.store.save_thread(&save) {
        tracing::error!("failed to save thread: {e:#}");
    }
}

/// Commit whatever the agent left uncommitted on its branch this turn.
async fn commit_leftovers(inner: &Inner, agent: &Agent, turn: u32) {
    let cwd = agent.cwd();
    if git::is_clean(&cwd).await.unwrap_or(true) {
        return;
    }
    let message = format!("muon: {} (turn {turn})", agent.title());
    match git::auto_commit_all(&cwd, &message).await {
        Ok(sha) => {
            let message = format!("Committed remaining changes ({})", &sha[..sha.len().min(7)]);
            agent.emit(&inner.emitter, AgentEvent::Notice { message });
        }
        Err(e) => {
            let message = format!("Couldn't commit the remaining changes: {e:#}");
            agent.emit(&inner.emitter, AgentEvent::Notice { message });
        }
    }
}

/// Run `agent`'s loop against `host` until the model is done, then tell the
/// host how the turn ended.
pub(crate) async fn run_loop(
    inner: &Arc<Inner>,
    agent: &Arc<Agent>,
    host: &dyn TurnHost,
    cancel: &CancellationToken,
) -> Result<(), LoopError> {
    muon_harness::run_loop(&EngineLoopAgent::new(inner, agent), host, cancel).await
}

/// [`Engine::run_turn_with`](super::Engine::run_turn_with): `agent`'s loop
/// against `host`, stopped like the agent's other turns. A stopped turn
/// isn't an error; the host hears how it ended either way.
pub(crate) async fn run_turn_with(
    inner: &Arc<Inner>,
    agent: &str,
    host: Arc<dyn TurnHost>,
) -> anyhow::Result<()> {
    let agent = inner.agent(agent)?;
    let cancel = agent.turn_token();
    match run_loop(inner, &agent, &*host, &cancel).await {
        Ok(()) | Err(LoopError::Cancelled) => Ok(()),
        Err(LoopError::Failed(reason)) => Err(anyhow::anyhow!(reason)),
        Err(LoopError::Host(error)) => Err(error),
    }
}
