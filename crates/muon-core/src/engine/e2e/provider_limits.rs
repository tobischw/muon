//! A reply's rate limits and the provider's credit reach Settings: the
//! engine keeps what the last reply reported and asks for the credit after it.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, is_idle, reply, use_model};
use crate::engine::Engine;
use crate::engine::NewThread;
use crate::protocol::{AgentOptions, Balance, Effort, PermissionMode, RateLimit};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

/// Answers once, with the rate limits a real reply's headers would give.
struct LimitsModel;

fn tokens_left() -> RateLimit {
    RateLimit {
        name: "Tokens".into(),
        limit: Some(1000),
        remaining: Some(400),
        resets_at: Some(5),
    }
}

#[async_trait]
impl Provider for LimitsModel {
    async fn stream(
        &self,
        _request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        Ok(ModelResponse {
            rate_limits: vec![tokens_left()],
            ..reply(
                vec![json!({"type": "text", "text": "Done."})],
                StopReason::EndTurn,
            )
        })
    }

    async fn balance(&self) -> Result<Option<Balance>, ProviderError> {
        Ok(Some(Balance {
            used: Some(1.5),
            ..Balance::default()
        }))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn replies_report_rate_limits_and_credit() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    // The built-in Anthropic file names no balance endpoint; this override does.
    std::fs::create_dir_all(home.path().join("providers")).unwrap();
    std::fs::write(
        home.path().join("providers/anthropic.json"),
        r#"{ "id": "anthropic", "name": "Anthropic", "api": "anthropic-messages",
             "baseUrl": "http://localhost:1", "auth": null,
             "balance": { "path": "key", "used": "/used" } }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(LimitsModel));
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
        .create_thread(NewThread::new(&project.id, "Hello", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;

    // The credit request runs in the background after the reply.
    let mut limits = Vec::new();
    for _ in 0..200 {
        limits = engine.inner.provider_limits.all();
        if limits.iter().any(|l| l.balance.is_some()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let anthropic = limits
        .iter()
        .find(|l| l.provider_id == "anthropic")
        .expect("limits for the thread's provider");
    assert_eq!(anthropic.rate_limits, [tokens_left()]);
    assert!(anthropic.rate_limits_at.is_some());
    assert_eq!(anthropic.balance.as_ref().unwrap().used, Some(1.5));
    assert!(anthropic.balance_error.is_none());
}
