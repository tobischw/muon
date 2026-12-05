//! An agent starts a dev server in the background, reads its output, stops
//! it, and leaves a watcher running that deleting the thread stops.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, is_idle, reply, tool_use, use_model};
use crate::engine::Engine;
use crate::engine::NewThread;
use crate::protocol::{
    AgentEvent, AgentOptions, Effort, PermissionMode, ProcessInfo, ProcessStatus,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

/// Starts a server and a watcher, reads the server's output, then stops it.
struct DevServerModel;

/// The process id in the result of tool call `call_id`.
fn started_id(messages: &[Value], call_id: &str) -> String {
    let result = messages
        .iter()
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .find(|block| block["tool_use_id"] == call_id)
        .and_then(|block| block["content"].as_str())
        .expect("the bash result");
    let start = result.find("pr_").expect("a process id");
    result[start..start + 15].to_owned()
}

#[async_trait]
impl Provider for DevServerModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let steps = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        let server = || started_id(&request.messages, "server");
        Ok(match steps {
            0 => reply(
                vec![
                    tool_use(
                        "server",
                        "bash",
                        json!({"command": "echo 'Local: http://localhost:4173/'; sleep 30", "background": true}),
                    ),
                    tool_use(
                        "watcher",
                        "bash",
                        json!({"command": "sleep 30", "background": true}),
                    ),
                ],
                StopReason::ToolUse,
            ),
            1 => {
                // Give the server a moment to print.
                tokio::time::sleep(Duration::from_millis(300)).await;
                reply(
                    vec![tool_use("read", "process_output", json!({"id": server()}))],
                    StopReason::ToolUse,
                )
            }
            2 => reply(
                vec![tool_use("stop", "stop_process", json!({"id": server()}))],
                StopReason::ToolUse,
            ),
            _ => reply(
                vec![json!({"type": "text", "text": "Server checked and stopped."})],
                StopReason::EndTurn,
            ),
        })
    }
}

fn updates(recorder: &Recorder) -> Vec<ProcessInfo> {
    recorder
        .events()
        .into_iter()
        .filter_map(|e| match e.event {
            AgentEvent::ProcessUpdated { process } => Some(process),
            _ => None,
        })
        .collect()
}

fn tool_output(recorder: &Recorder, call_id: &str) -> String {
    recorder
        .events()
        .into_iter()
        .find_map(|e| match e.event {
            AgentEvent::ToolFinished { result } if result.call_id == call_id => Some(result.output),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no result for {call_id}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_run_check_and_stop_background_processes() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(DevServerModel));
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
        .create_thread(NewThread::new(&project.id, "Start the dev server", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;

    let read = tool_output(&recorder, "read");
    assert!(read.contains("Local: http://localhost:4173/"), "{read}");
    assert!(read.contains("listening on localhost:4173"), "{read}");
    assert!(tool_output(&recorder, "stop").starts_with("Stopped process"));

    // The server: started for its call, found its port, then was stopped.
    let processes = engine.list_processes(Some(&thread));
    assert_eq!(processes.len(), 2);
    // The two calls run in parallel (each behind hooks), so either may start first.
    let started_by = |call: &str| {
        processes
            .iter()
            .find(|p| p.call_id.as_deref() == Some(call))
            .unwrap_or_else(|| panic!("no process for {call}: {processes:#?}"))
    };
    let (watcher, server) = (started_by("watcher"), started_by("server"));
    assert_eq!(server.status, ProcessStatus::Killed);
    assert_eq!(server.ports, [4173]);
    let server_updates: Vec<ProcessInfo> = updates(&recorder)
        .into_iter()
        .filter(|p| p.id == server.id)
        .collect();
    assert_eq!(server_updates[0].status, ProcessStatus::Running);
    assert!(server_updates[0].background);
    let log = engine.process_output(&server.id).unwrap();
    assert!(log.head.starts_with("Local: http://localhost:4173/"));
    assert!(
        home.path()
            .join(format!("threads/{thread}/processes/{}.log", server.id))
            .exists()
    );

    // The watcher outlives the turn; deleting the thread stops it.
    assert_eq!(watcher.status, ProcessStatus::Running);
    let pid = watcher.pid.unwrap() as libc::pid_t;
    engine.delete_thread(&thread).await.unwrap();
    // SAFETY: signal 0 only checks whether the group still has members.
    assert_ne!(unsafe { libc::killpg(pid, 0) }, 0, "the watcher still runs");
    assert!(engine.list_processes(Some(&thread)).is_empty());
}
