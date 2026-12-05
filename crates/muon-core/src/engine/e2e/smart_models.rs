//! Smart models: a thread on a frontier model delegates with `tier: "fast"`,
//! and its subagent's requests go to the provider's fast model at low
//! effort, recorded in the subagent's info. With the setting off, the
//! subagent runs on the thread's model and `task` has no `tier`.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, is_idle, reply, tool_use, use_model};
use crate::engine::Engine;
use crate::engine::NewThread;
use crate::protocol::{AgentEvent, AgentKind, AgentOptions, Effort, PermissionMode};
use crate::provider::{
    ListedModel, ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const THREAD_MODEL: &str = "anthropic:claude-opus-5-5";

/// What each request asked for: whether a subagent sent it, the model, the
/// effort, and whether `task` offered a `tier`.
type Sent = (bool, String, Effort, bool);

/// Delegates once with `tier: "fast"`, then finishes; subagents report at once.
#[derive(Default)]
struct DelegatingModel {
    sent: Mutex<Vec<Sent>>,
}

#[async_trait]
impl Provider for DelegatingModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let subagent = request.system.starts_with("You are a Muon subagent");
        let offers_tier = request
            .tools
            .iter()
            .any(|t| t["name"] == "task" && t["input_schema"]["properties"]["tier"].is_object());
        self.sent.lock().unwrap().push((
            subagent,
            request.model.clone(),
            request.effort,
            offers_tier,
        ));
        let replied = request.messages.iter().any(|m| m["role"] == "assistant");
        Ok(if subagent || replied {
            reply(
                vec![json!({"type": "text", "text": "Done."})],
                StopReason::EndTurn,
            )
        } else {
            let task =
                json!({"description": "Inspect the module", "prompt": "inspect", "tier": "fast"});
            reply(vec![tool_use("t1", "task", task)], StopReason::ToolUse)
        })
    }
}

/// Run one delegating thread with `agent.smartModels` set to `smart`; what
/// the model was sent, and the model the subagent was announced with.
async fn delegate_once(smart: bool) -> (Vec<Sent>, String) {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let settings = json!({
        "context.projectContext": false,
        "threads.useWorktrees": false,
        "agent.smartModels": smart,
    });
    std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    {
        let mut providers = engine.inner.providers.write().unwrap();
        let listed = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
            .map(|id| ListedModel {
                id: id.into(),
                ..ListedModel::default()
            })
            .to_vec();
        *providers = Arc::new(providers.with_models("anthropic", listed));
    }
    let model = Arc::new(DelegatingModel::default());
    use_model(&engine, model.clone());

    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: THREAD_MODEL.into(),
        effort: Effort::High,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Inspect it", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;

    let spawned = recorder
        .events()
        .into_iter()
        .find_map(|e| match e.event {
            AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent => Some(agent),
            _ => None,
        })
        .expect("a subagent was spawned");
    let sent = model.sent.lock().unwrap().clone();
    (sent, spawned.options.model)
}

#[tokio::test(flavor = "multi_thread")]
async fn fast_tier_subagents_run_on_the_fast_model() {
    let (sent, announced) = delegate_once(true).await;
    assert_eq!(announced, "anthropic:claude-haiku-5-5");
    let thread: Vec<&Sent> = sent.iter().filter(|s| !s.0).collect();
    let subagent: Vec<&Sent> = sent.iter().filter(|s| s.0).collect();
    assert!(!subagent.is_empty() && !thread.is_empty());
    for (_, model, effort, offers_tier) in thread {
        assert_eq!((model.as_str(), *effort), ("claude-opus-5-5", Effort::High));
        assert!(offers_tier, "the thread's task tool takes a tier");
    }
    for (_, model, effort, _) in subagent {
        assert_eq!((model.as_str(), *effort), ("claude-haiku-5-5", Effort::Low));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn with_smart_models_off_subagents_use_the_thread_model() {
    let (sent, announced) = delegate_once(false).await;
    assert_eq!(announced, THREAD_MODEL);
    assert!(sent.iter().any(|s| s.0), "the subagent ran");
    for (_, model, effort, offers_tier) in &sent {
        assert_eq!((model.as_str(), *effort), ("claude-opus-5-5", Effort::High));
        assert!(!offers_tier, "no tier without smart models");
    }
}
