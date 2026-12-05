//! Deleting a thread while it works: mid-reply, mid-command and while a
//! subagent runs. Nothing of it may come back: not in `snapshot`, not on
//! disk, not after a restart, and its worker must let go of it.

use std::collections::HashSet;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, reply, tool_use, use_model};
use crate::engine::agent::Agent;
use crate::engine::{Engine, NewThread};
use crate::protocol::{AgentEvent, AgentKind, AgentOptions, Effort, Envelope, PermissionMode};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

/// Where the thread is when it's deleted.
#[derive(Clone, Copy)]
enum Moment {
    /// The model is still answering.
    Replying,
    /// A long command is running.
    RunningCommand,
    /// A subagent is answering.
    SubagentReplying,
}

/// Works until stopped at the chosen moment; never finishes on its own.
struct NeverDone(Moment);

#[async_trait]
impl Provider for NeverDone {
    async fn stream(
        &self,
        request: &ModelRequest,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let subagent = request.system.starts_with("You are a Muon subagent");
        let first_step = !request.messages.iter().any(|m| m["role"] == "assistant");
        let call = match self.0 {
            Moment::RunningCommand if first_step && !subagent => {
                Some(tool_use("b1", "bash", json!({"command": "sleep 30"})))
            }
            Moment::SubagentReplying if first_step && !subagent => Some(tool_use(
                "t1",
                "task",
                json!({"description": "Map the API", "prompt": "map api"}),
            )),
            _ => None,
        };
        if let Some(call) = call {
            return Ok(reply(vec![call], StopReason::ToolUse));
        }
        on_event(StreamEvent::TextDelta("Working on it".into()));
        cancel.cancelled().await;
        Err(ProviderError::Cancelled)
    }
}

/// The thread and every agent under it, from the events seen so far.
fn tree(events: &[Envelope], thread: &str) -> HashSet<String> {
    let mut agents: HashSet<String> = events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::Spawned { agent } if agent.root_id == thread => Some(agent.id.clone()),
            _ => None,
        })
        .collect();
    agents.insert(thread.to_owned());
    agents
}

async fn wait_until_dropped(what: &str, agent: &Weak<Agent>) {
    for _ in 0..500 {
        if agent.upgrade().is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} is still held: its worker never ended");
}

async fn delete_while(moment: Moment) {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    git(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "init"],
    )
    .await;
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(NeverDone(moment)));
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Long work", options))
        .await
        .unwrap();

    // Wait for the moment, and keep a weak handle on whoever is working.
    let busy = match moment {
        Moment::Replying => thread.clone(),
        Moment::RunningCommand => {
            recorder
                .wait_for("the command", |e| {
                    matches!(&e.event, AgentEvent::ProcessUpdated { process } if process.thread_id == thread)
                })
                .await;
            thread.clone()
        }
        Moment::SubagentReplying => {
            recorder
                .wait_for("the subagent", |e| {
                    matches!(&e.event, AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent)
                })
                .await
                .agent_id
        }
    };
    recorder
        .wait_for("a reply under way", |e| {
            (e.agent_id == busy && matches!(e.event, AgentEvent::TextDelta { .. }))
                || matches!(&e.event, AgentEvent::ProcessUpdated { process } if process.agent_id == busy)
        })
        .await;
    let thread_agent = Arc::downgrade(&engine.inner.agent(&thread).unwrap());
    let busy_agent = Arc::downgrade(&engine.inner.agent(&busy).unwrap());
    let branch = engine
        .inner
        .agent(&thread)
        .unwrap()
        .info
        .branch
        .clone()
        .unwrap();

    let started = Instant::now();
    engine.delete_thread(&thread).await.unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the turn stopped on its own rather than being aborted"
    );

    wait_until_dropped("the thread", &thread_agent).await;
    wait_until_dropped("the working agent", &busy_agent).await;

    // Whatever was still in flight goes nowhere.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let agents = tree(&recorder.events(), &thread);
    assert!(
        engine
            .snapshot()
            .iter()
            .all(|e| !agents.contains(&e.agent_id))
    );
    let events = recorder.events();
    let deleted_at = events
        .iter()
        .position(|e| e.agent_id == thread && matches!(e.event, AgentEvent::Deleted))
        .expect("the UI heard about the delete");
    assert!(
        events[deleted_at + 1..]
            .iter()
            .all(|e| !agents.contains(&e.agent_id)),
        "nothing after the delete: {:#?}",
        &events[deleted_at..]
    );
    assert!(!home.path().join("threads").join(&thread).exists());
    let refs = tokio::process::Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["for-each-ref", "--format=%(refname)"])
        .output()
        .await
        .unwrap();
    let refs = String::from_utf8_lossy(&refs.stdout);
    assert!(
        !refs.contains(&thread) && !refs.contains(&branch),
        "no branch or checkpoint left: {refs}"
    );

    // And nothing comes back after a restart.
    engine.shutdown();
    drop(engine);
    let reopened = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    assert!(reopened.inner.agent(&thread).is_err());
    assert!(
        reopened
            .snapshot()
            .iter()
            .all(|e| !agents.contains(&e.agent_id))
    );
    assert!(!home.path().join("threads").join(&thread).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_thread_mid_reply_leaves_nothing() {
    delete_while(Moment::Replying).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_thread_mid_command_leaves_nothing() {
    delete_while(Moment::RunningCommand).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_thread_while_its_subagent_works_leaves_nothing() {
    delete_while(Moment::SubagentReplying).await;
}
