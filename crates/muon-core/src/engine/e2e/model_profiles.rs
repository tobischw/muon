//! Model profiles: a thread on Gemini delegates, and its subagent runs on
//! the model the chosen profile names for the tier, from another provider,
//! up to and including the thread's own tier; or, when that provider has no
//! key or the model costs more, on the thread's own provider, as without a
//! profile (the default).

use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, SkipsTitles, bundled_extensions, is_idle, reply, tool_use};
use crate::engine::{Engine, NewThread};
use crate::protocol::{AgentEvent, AgentKind, AgentOptions, Effort, PermissionMode};
use crate::provider::{
    ListedModel, ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const CARBON: &str = "gemini:gemini-4-carbon";
const NEON: &str = "gemini:gemini-4-neon";

/// The bundled profile with Claude for hard and everyday work and Gemini Flash-Lite for quick work.
const MIXED: &str = "muon.providers/claude-gemini-lite";

/// What each request asked for: whether a subagent sent it, the provider's
/// own model id, and the effort.
type Sent = (bool, String, Effort);

/// Answers for both providers. The thread delegates once with `tier`, then
/// finishes; subagents report at once.
struct DelegatingModel {
    tier: &'static str,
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
        self.sent
            .lock()
            .unwrap()
            .push((subagent, request.model.clone(), request.effort));
        let replied = request.messages.iter().any(|m| m["role"] == "assistant");
        Ok(if subagent || replied {
            reply(
                vec![json!({"type": "text", "text": "Done."})],
                StopReason::EndTurn,
            )
        } else {
            let task = json!({"description": "Do the work", "prompt": "do it", "tier": self.tier});
            reply(vec![tool_use("t1", "task", task)], StopReason::ToolUse)
        })
    }
}

/// One run's setup: the thread's model, the tier it delegates with, and
/// what goes in settings.json besides the basics.
struct Run {
    thread_model: &'static str,
    tier: &'static str,
    settings: Value,
}

struct Delegated {
    engine: Engine,
    /// The model the subagent was announced with.
    announced: String,
    sent: Vec<Sent>,
    /// The repository and home, kept while the engine may read them.
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

/// A provider that needs a key from a variable no one sets, so it never has one.
const KEYLESS_PROVIDER: &str = r#"{"id":"keyless","name":"Keyless","api":"openai-chat",
    "baseUrl":"http://localhost:1/v1","auth":{"env":"MUON_TEST_NEVER_SET_KEY"},
    "modelList":"none","models":["small-1"]}"#;

fn write_home(home: &Path, settings: &Value) {
    let mut all = json!({
        "context.projectContext": false,
        "threads.useWorktrees": false,
        "agent.smartModels": true,
    });
    for (key, value) in settings.as_object().unwrap() {
        all[key] = value.clone();
    }
    std::fs::write(home.join("settings.json"), all.to_string()).unwrap();
    // Saved keys, so a key in the environment doesn't change the outcome.
    std::fs::write(
        home.join("config.json"),
        r#"{ "apiKeys": { "anthropic": "test", "gemini": "test" } }"#,
    )
    .unwrap();
    std::fs::create_dir_all(home.join("providers")).unwrap();
    std::fs::write(home.join("providers/keyless.json"), KEYLESS_PROVIDER).unwrap();
}

fn listed(ids: &[&str]) -> Vec<ListedModel> {
    ids.iter()
        .map(|id| ListedModel {
            id: (*id).into(),
            ..ListedModel::default()
        })
        .collect()
}

async fn delegate_once(run: Run) -> Delegated {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    write_home(home.path(), &run.settings);
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(DelegatingModel {
        tier: run.tier,
        sent: Mutex::default(),
    });
    {
        let mut providers = engine.inner.providers.write().unwrap();
        let anthropic = [
            "claude-haiku-5-5",
            "claude-sonnet-5-5",
            "claude-opus-5-5",
            "claude-fable-5-2",
        ];
        let gemini = ["gemini-3.5-flash-lite", "gemini-4-neon", "gemini-4-carbon"];
        let scripted: Arc<dyn Provider> = Arc::new(SkipsTitles(model.clone()));
        *providers = Arc::new(
            providers
                .with_models("anthropic", listed(&anthropic))
                .with_models("gemini", listed(&gemini))
                .with_provider("anthropic", scripted.clone())
                .with_provider("gemini", scripted),
        );
    }

    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: run.thread_model.into(),
        effort: Effort::High,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Do it", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    let announced = recorder
        .events()
        .into_iter()
        .find_map(|e| match e.event {
            AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent => {
                Some(agent.options.model)
            }
            _ => None,
        })
        .expect("a subagent was spawned");
    let sent = model.sent.lock().unwrap().clone();
    Delegated {
        engine,
        announced,
        sent,
        _dirs: (repo, home),
    }
}

fn models_sent(sent: &[Sent], by_subagent: bool) -> Vec<(String, Effort)> {
    sent.iter()
        .filter(|s| s.0 == by_subagent)
        .map(|(_, model, effort)| (model.clone(), *effort))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mixed_profile_runs_everyday_work_on_another_provider() {
    let outcome = delegate_once(Run {
        thread_model: CARBON,
        tier: "standard",
        settings: json!({ "agent.modelProfile": MIXED }),
    })
    .await;
    assert_eq!(outcome.announced, "anthropic:claude-sonnet-5-5");
    let thread = models_sent(&outcome.sent, false);
    let subagent = models_sent(&outcome.sent, true);
    assert!(!thread.is_empty() && !subagent.is_empty());
    assert!(
        thread.iter().all(|(m, _)| m == "gemini-4-carbon"),
        "the thread stays on its model: {thread:?}"
    );
    assert!(
        subagent
            .iter()
            .all(|s| *s == ("claude-sonnet-5-5".into(), Effort::High)),
        "{subagent:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_profiles_key_the_threads_provider_serves_the_tier() {
    let settings = json!({
        "agent.modelProfiles": [
            { "id": "keyless", "title": "Keyless", "tiers": { "standard": "keyless:small-*" } }
        ],
        "agent.modelProfile": "user/keyless",
    });
    let outcome = delegate_once(Run {
        thread_model: CARBON,
        tier: "standard",
        settings,
    })
    .await;
    assert_eq!(outcome.announced, NEON);
    // The picker says why the profile can't be used.
    let profiles = outcome.engine.model_profiles();
    let keyless = profiles.iter().find(|p| p.id == "user/keyless").unwrap();
    assert_eq!(keyless.standard.model, None);
    assert_eq!(keyless.standard.needs_keys, ["keyless"]);
    let mixed = profiles.iter().find(|p| p.id == MIXED).unwrap();
    assert_eq!(
        mixed.fast.model.as_deref(),
        Some("gemini:gemini-3.5-flash-lite")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_picks_the_model_for_the_threads_own_tier() {
    // Neon is a standard model, and the profile's Sonnet costs less: everyday work moves to it.
    let outcome = delegate_once(Run {
        thread_model: NEON,
        tier: "standard",
        settings: json!({ "agent.modelProfile": MIXED }),
    })
    .await;
    assert_eq!(outcome.announced, "anthropic:claude-sonnet-5-5");
    let subagent = models_sent(&outcome.sent, true);
    assert!(!subagent.is_empty());
    assert!(
        subagent
            .iter()
            .all(|s| *s == ("claude-sonnet-5-5".into(), Effort::High)),
        "{subagent:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn hard_work_on_a_frontier_thread_uses_the_profiles_frontier_model() {
    let outcome = delegate_once(Run {
        thread_model: CARBON,
        tier: "frontier",
        settings: json!({ "agent.modelProfile": MIXED }),
    })
    .await;
    assert_eq!(outcome.announced, "anthropic:claude-opus-5-5");
    assert!(
        models_sent(&outcome.sent, true)
            .iter()
            .all(|s| *s == ("claude-opus-5-5".into(), Effort::High))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pricier_model_of_the_threads_tier_is_refused() {
    // Fable costs twice what Carbon does: hard work stays on the thread's model.
    let settings = json!({
        "agent.modelProfiles": [
            { "id": "fable", "title": "Fable", "tiers": { "frontier": "anthropic:claude-fable-*" } }
        ],
        "agent.modelProfile": "user/fable",
    });
    let outcome = delegate_once(Run {
        thread_model: CARBON,
        tier: "frontier",
        settings,
    })
    .await;
    assert_eq!(outcome.announced, CARBON);
    assert!(
        models_sent(&outcome.sent, true)
            .iter()
            .all(|s| *s == ("gemini-4-carbon".into(), Effort::High))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn by_default_tiers_come_from_the_threads_provider() {
    let outcome = delegate_once(Run {
        thread_model: CARBON,
        tier: "standard",
        settings: json!({}),
    })
    .await;
    assert_eq!(outcome.announced, NEON);
    // Work at the thread's own tier stays on its model.
    for (thread_model, tier) in [(NEON, "standard"), (CARBON, "frontier")] {
        let same = delegate_once(Run {
            thread_model,
            tier,
            settings: json!({}),
        })
        .await;
        assert_eq!(same.announced, thread_model);
    }
    let fast = delegate_once(Run {
        thread_model: CARBON,
        tier: "fast",
        settings: json!({}),
    })
    .await;
    assert_eq!(fast.announced, "gemini:gemini-3.5-flash-lite");
    assert!(
        models_sent(&fast.sent, true)
            .iter()
            .all(|s| *s == ("gemini-3.5-flash-lite".into(), Effort::Low))
    );
}
