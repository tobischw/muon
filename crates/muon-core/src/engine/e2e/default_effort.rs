//! New threads' effort: the user's default effort if they chose one, else
//! the model's own (from its provider's hints), and saving the defaults
//! keeps an effort left as shown following the model.

use super::bundled_extensions;
use crate::engine::Engine;
use crate::protocol::{AgentOptions, Effort, PermissionMode};

const OPUS: &str = "anthropic:claude-opus-5-5";
const SONNET: &str = "anthropic:claude-sonnet-5-5";

fn open(settings: &str) -> (Engine, tempfile::TempDir) {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        std::sync::Arc::new(super::Recorder::default()),
    )
    .unwrap();
    (engine, home)
}

fn saved(home: &tempfile::TempDir) -> serde_json::Value {
    let text = std::fs::read_to_string(home.path().join("settings.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn new_threads_take_the_models_own_effort_unless_one_was_chosen() {
    let (engine, _home) = open(&format!(r#"{{ "agent.defaultModel": "{OPUS}" }}"#));
    assert_eq!(engine.settings().defaults.effort, Effort::Medium);
    let (engine, _home) = open(&format!(r#"{{ "agent.defaultModel": "{SONNET}" }}"#));
    assert_eq!(engine.settings().defaults.effort, Effort::High);
    // Following the model's default, said outright.
    let (engine, _home) = open(&format!(
        r#"{{ "agent.defaultModel": "{OPUS}", "agent.defaultEffort": "model" }}"#
    ));
    assert_eq!(engine.settings().defaults.effort, Effort::Medium);
    // A choice from before stays.
    let (engine, _home) = open(&format!(
        r#"{{ "agent.defaultModel": "{OPUS}", "agent.defaultEffort": "xhigh" }}"#
    ));
    assert_eq!(engine.settings().defaults.effort, Effort::Xhigh);
    // Except a saved "high": onboarding saved it for everyone, so the store
    // resets it to the model's own once (see `Store::forget_saved_high_effort`).
    let (engine, _home) = open(&format!(
        r#"{{ "agent.defaultModel": "{OPUS}", "agent.defaultEffort": "high" }}"#
    ));
    assert_eq!(engine.settings().defaults.effort, Effort::Medium);
}

#[tokio::test]
async fn saving_the_defaults_keeps_only_a_changed_effort() {
    let (engine, home) = open(&format!(r#"{{ "agent.defaultModel": "{OPUS}" }}"#));
    let mut options = AgentOptions {
        model: OPUS.into(),
        effort: Effort::Medium,
        mode: PermissionMode::AutoEdit,
    };
    // Onboarding saves what it showed: the effort keeps following the model.
    engine.set_defaults(options.clone()).unwrap();
    let settings = saved(&home);
    assert_eq!(settings["agent.defaultMode"], "autoEdit");
    assert!(settings.get("agent.defaultEffort").is_none(), "{settings}");

    options.effort = Effort::Xhigh;
    engine.set_defaults(options.clone()).unwrap();
    assert_eq!(saved(&home)["agent.defaultEffort"], "xhigh");
    assert_eq!(engine.settings().defaults.effort, Effort::Xhigh);
    // Back to what the model would pick: saved too, since it differs from the choice.
    options.effort = Effort::Medium;
    engine.set_defaults(options).unwrap();
    assert_eq!(saved(&home)["agent.defaultEffort"], "medium");
}
