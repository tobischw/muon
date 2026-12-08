//! One model call's stats go out as a `modelCall` event: its duration, the
//! tokens it used, and the error when it failed. A provider whose base URL is
//! loopback is reported as `local`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::{bundled_extensions, reply, use_model};
use crate::engine::NewThread;
use crate::engine::{Engine, EventSink};
use crate::protocol::{AgentEvent, AgentOptions, AgentStatus, Effort, Envelope, PermissionMode};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

#[derive(Default)]
struct Sink {
    envelopes: Mutex<Vec<Envelope>>,
}

impl EventSink for Sink {
    fn emit(&self, envelope: &Envelope) {
        self.envelopes.lock().unwrap().push(envelope.clone());
    }
}

/// Answers every call with a short reply, so a successful `modelCall` is emitted.
#[derive(Default)]
struct Answerer;

#[async_trait]
impl Provider for Answerer {
    async fn stream(
        &self,
        _request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        Ok(reply(
            vec![json!({ "type": "text", "text": "Done" })],
            StopReason::EndTurn,
        ))
    }
}

/// Fails its first call, so the failure path emits a `modelCall` with an error.
#[derive(Default)]
struct FailsOnce(Mutex<u32>);

#[async_trait]
impl Provider for FailsOnce {
    async fn stream(
        &self,
        _request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let mut calls = self.0.lock().unwrap();
        *calls += 1;
        if *calls == 1 {
            return Err(ProviderError::Api("the server said no".into()));
        }
        Ok(reply(
            vec![json!({ "type": "text", "text": "Done" })],
            StopReason::EndTurn,
        ))
    }
}

async fn engine_with(sink: Arc<Sink>) -> (Engine, tempfile::TempDir, tempfile::TempDir) {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        json!({ "threads.useWorktrees": false, "context.projectContext": false }).to_string(),
    )
    .unwrap();
    let engine = Engine::open(home.path().to_path_buf(), bundled_extensions(), sink).unwrap();
    (engine, repo, home)
}

/// Wait for the thread's turn to end (idle or failed), returning its events.
async fn wait_end(sink: &Sink, thread: &str) -> Vec<Envelope> {
    for _ in 0..500 {
        let envelopes = sink.envelopes.lock().unwrap().clone();
        if envelopes.iter().any(|e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle | AgentStatus::Failed,
                        ..
                    }
                )
        }) {
            return envelopes;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{thread} never ended its turn");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_successful_call_reports_its_model_and_usage() {
    let sink = Arc::new(Sink::default());
    let (engine, repo, _home) = engine_with(sink.clone()).await;
    use_model(&engine, Arc::new(Answerer));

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
        .create_thread(NewThread::new(&project.id, "Call stats", options))
        .await
        .unwrap();

    let envelopes = wait_end(&sink, &thread).await;
    let calls: Vec<AgentEvent> = envelopes
        .iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match &e.event {
            AgentEvent::ModelCall { .. } => Some(e.event.clone()),
            _ => None,
        })
        .collect();
    assert!(!calls.is_empty(), "the engine emitted no modelCall events");
    let answered = calls.iter().any(|c| {
        matches!(c, AgentEvent::ModelCall { usage, error: None, .. } if usage.output_tokens > 0)
    });
    assert!(answered, "the successful call was not reported");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_call_reports_its_error() {
    let sink = Arc::new(Sink::default());
    let (engine, repo, _home) = engine_with(sink.clone()).await;
    use_model(&engine, Arc::new(FailsOnce::default()));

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
        .create_thread(NewThread::new(&project.id, "Call stats", options))
        .await
        .unwrap();

    let envelopes = wait_end(&sink, &thread).await;
    let failed = envelopes.iter().any(|e| {
        e.agent_id == thread
            && matches!(
                &e.event,
                AgentEvent::ModelCall { error: Some(msg), .. } if msg.contains("the server said no")
            )
    });
    assert!(failed, "the failed call was not reported");
}

/// A provider file with a loopback base URL is reported as `local`.
#[tokio::test]
async fn a_loopback_provider_is_local() {
    let sink = Arc::new(Sink::default());
    let (engine, _repo, _home) = engine_with(sink).await;
    let summary = engine
        .install_provider(
            r#"{
                "id": "ollama",
                "name": "Ollama",
                "api": "openai-chat",
                "baseUrl": "http://localhost:11434/v1",
                "auth": null,
                "preferred": ["qwen3-coder:30b"]
            }"#,
        )
        .unwrap();
    assert!(summary.local, "a loopback provider must be local");
    let hosted = engine
        .providers()
        .iter()
        .find(|p| p.id == "openai")
        .cloned()
        .unwrap();
    assert!(!hosted.local, "a hosted provider must not be local");
}