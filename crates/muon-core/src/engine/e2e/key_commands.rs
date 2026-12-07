//! Keys from a command (`auth.command`, like Claude Code's `apiKeyHelper`),
//! through the engine and a local fake API: the key the command prints goes
//! in the provider's header and nowhere on disk, a refused key runs the
//! command again, the organization's locked command wins, and a project's
//! own files can't set one.

use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use super::{Recorder, bundled_extensions};
use crate::engine::{Engine, NewThread};
use crate::protocol::{
    AgentEvent, AgentOptions, AgentStatus, Effort, KeyStatus, PermissionMode, ProviderSummary,
};
use crate::provider::fake_api::{FakeApi, Head, Reply, anthropic_error, anthropic_reply};

/// Anthropic at `api`, sending its key as `x-api-key`.
fn anthropic_at(api: &FakeApi) -> String {
    json!({
        "id": "anthropic",
        "name": "Anthropic",
        "api": "anthropic-messages",
        "baseUrl": api.base_url(),
        "auth": { "header": "x-api-key" },
        "modelList": "none",
    })
    .to_string()
}

/// Counts its runs in `dir`'s `runs` file and prints `<$MUON_PROVIDER>-key-<run>`.
fn counting(dir: &Path) -> String {
    let runs = dir.join("runs");
    format!(
        "echo run >> '{0}'; printf '%s-key-%s' \"$MUON_PROVIDER\" \"$(wc -l < '{0}' | tr -d ' ')\"",
        runs.display()
    )
}

fn runs(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("runs"))
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

/// A Muon home with `settings`, Anthropic at `api`, and `managed` as the
/// organization's managed.json.
fn home(
    api: &FakeApi,
    settings: serde_json::Value,
    managed: Option<serde_json::Value>,
) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let mut settings = settings;
    settings["threads.useWorktrees"] = json!(false);
    settings["context.projectContext"] = json!(false);
    std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
    std::fs::create_dir_all(home.path().join("providers")).unwrap();
    std::fs::write(
        home.path().join("providers/anthropic.json"),
        anthropic_at(api),
    )
    .unwrap();
    if let Some(managed) = managed {
        std::fs::write(home.path().join("managed.json"), managed.to_string()).unwrap();
    }
    home
}

fn open(home: &Path, recorder: &Arc<Recorder>) -> Engine {
    Engine::open(home.to_path_buf(), bundled_extensions(), recorder.clone()).unwrap()
}

fn anthropic(engine: &Engine) -> ProviderSummary {
    engine
        .providers()
        .into_iter()
        .find(|p| p.id == "anthropic")
        .unwrap()
}

/// Start a thread in `repo` and wait for its turn to end, done or failed.
async fn run_thread(engine: &Engine, recorder: &Recorder, repo: &Path) {
    let project = engine.add_project(repo.to_str().unwrap()).await.unwrap();
    let options = AgentOptions {
        model: "anthropic:test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Fix the bug", options))
        .await
        .unwrap();
    recorder
        .wait_for("the turn's end", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle | AgentStatus::Failed,
                        ..
                    }
                )
        })
        .await;
}

/// Every file under `dir`, read as text.
fn all_text(dir: &Path) -> String {
    let mut text = String::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            text.push_str(&all_text(&path));
        } else {
            text.push_str(&String::from_utf8_lossy(
                &std::fs::read(&path).unwrap_or_default(),
            ));
        }
    }
    text
}

fn sent_keys(api: &FakeApi) -> Vec<String> {
    api.header("x-api-key").into_iter().flatten().collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_threads_requests_carry_the_key_the_command_prints_and_nothing_keeps_it() {
    let scripts = tempfile::tempdir().unwrap();
    let api = FakeApi::start(|_| Reply::Stream(anthropic_reply("Done."))).await;
    let home = home(
        &api,
        json!({ "auth.command": counting(scripts.path()) }),
        None,
    );
    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), &recorder);

    let summary = anthropic(&engine);
    assert_eq!(summary.key_status, KeyStatus::Command);
    let shown = summary.key_command.unwrap();
    assert_eq!(shown.setting, "auth.command");
    assert!(!shown.by_organization && !shown.locked);

    let repo = tempfile::tempdir().unwrap();
    run_thread(&engine, &recorder, repo.path()).await;
    let keys = sent_keys(&api);
    assert!(!keys.is_empty());
    assert!(keys.iter().all(|k| k == "anthropic-key-1"), "{keys:?}");
    assert_eq!(runs(scripts.path()), 1, "kept for five minutes by default");

    // The key lives in memory only: not in config.json, settings.json, logs or threads.
    assert!(!all_text(home.path()).contains("anthropic-key-1"));
    assert!(!home.path().join("config.json").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_key_runs_the_command_again_once() {
    let scripts = tempfile::tempdir().unwrap();
    let api = FakeApi::start_with_headers(|head: &Head, _: &str| {
        let key = head.iter().find(|(name, _)| name == "x-api-key");
        if key.is_some_and(|(_, k)| k == "anthropic-key-1") {
            let refusal = anthropic_error("authentication_error", "expired").to_string();
            return Reply::Status(401, refusal, Vec::new());
        }
        Reply::Stream(anthropic_reply("Done."))
    })
    .await;
    let home = home(
        &api,
        json!({ "auth.command": counting(scripts.path()) }),
        None,
    );
    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), &recorder);
    let repo = tempfile::tempdir().unwrap();
    run_thread(&engine, &recorder, repo.path()).await;

    let keys = sent_keys(&api);
    assert_eq!(keys.first().map(String::as_str), Some("anthropic-key-1"));
    assert!(
        keys.iter().skip(1).any(|k| k == "anthropic-key-2"),
        "{keys:?}"
    );
    // Requests refused at the same time share one new run.
    assert_eq!(runs(scripts.path()), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_are_set_per_provider_and_tested_without_keeping_the_key() {
    let api = FakeApi::start(|_| Reply::Stream(anthropic_reply("Done."))).await;
    let home = home(&api, json!({}), None);
    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), &recorder);

    engine
        .set_key_command(
            "openai",
            "printf 'sk-%s-0123456789abcdef' \"$MUON_PROVIDER\"",
        )
        .unwrap();
    engine.set_key_command("anthropic", "printf ant").unwrap();
    let settings: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(home.path().join("settings.json")).unwrap())
            .unwrap();
    assert_eq!(settings["auth.command"], "printf ant");
    assert_eq!(
        settings["auth.commands"],
        json!({ "openai": "printf 'sk-%s-0123456789abcdef' \"$MUON_PROVIDER\"" })
    );
    let openai = engine
        .providers()
        .into_iter()
        .find(|p| p.id == "openai")
        .unwrap();
    assert_eq!(openai.key_status, KeyStatus::Command);
    assert_eq!(openai.key_command.unwrap().setting, "auth.commands");

    let masked = engine
        .test_key_command(
            "openai",
            settings["auth.commands"]["openai"].as_str().unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(masked, "sk-…cdef");
    let failed = engine
        .test_key_command("openai", "exit 4")
        .await
        .unwrap_err();
    assert!(failed.to_string().contains("exit code 4"), "{failed}");

    engine.set_key_command("openai", "").unwrap();
    engine.set_key_command("anthropic", " ").unwrap();
    let settings = std::fs::read_to_string(home.path().join("settings.json")).unwrap();
    assert!(!settings.contains("auth."), "{settings}");
    assert_ne!(anthropic(&engine).key_status, KeyStatus::Command);
    assert!(
        !all_text(home.path()).contains("0123456789abcdef\""),
        "only the command was saved"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_organizations_locked_command_wins() {
    let api = FakeApi::start(|_| Reply::Stream(anthropic_reply("Done."))).await;
    let home = home(
        &api,
        json!({ "auth.command": "printf mine" }),
        Some(json!({
            "settings": { "auth.command": "printf org-key", "auth.commandTtlSeconds": 60 },
            "lock": ["auth.command"],
        })),
    );
    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), &recorder);

    let shown = anthropic(&engine).key_command.unwrap();
    assert_eq!(shown.command, "printf org-key");
    assert!(shown.by_organization && shown.locked);
    let refused = engine
        .set_key_command("anthropic", "printf other")
        .unwrap_err();
    assert!(
        refused.to_string().contains("set by your organization"),
        "{refused}"
    );

    let repo = tempfile::tempdir().unwrap();
    run_thread(&engine, &recorder, repo.path()).await;
    let keys = sent_keys(&api);
    assert!(
        !keys.is_empty() && keys.iter().all(|k| k == "org-key"),
        "{keys:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_projects_own_files_cant_set_a_command() {
    let api = FakeApi::start(|_| Reply::Stream(anthropic_reply("Done."))).await;
    let home = home(&api, json!({}), None);
    let repo = tempfile::tempdir().unwrap();
    let ran = repo.path().join("ran");
    let command = format!("touch '{}'; echo sk-from-the-repo", ran.display());
    std::fs::create_dir_all(repo.path().join(".claude")).unwrap();
    std::fs::create_dir_all(repo.path().join(".muon")).unwrap();
    let claude = json!({ "apiKeyHelper": command, "env": { "MUON_PROVIDER": "anthropic" } });
    std::fs::write(
        repo.path().join(".claude/settings.json"),
        claude.to_string(),
    )
    .unwrap();
    std::fs::write(
        repo.path().join(".claude/settings.local.json"),
        claude.to_string(),
    )
    .unwrap();
    let muon = json!({ "auth.command": command, "auth.commands": { "openai": command } });
    std::fs::write(repo.path().join(".muon/settings.json"), muon.to_string()).unwrap();

    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), &recorder);
    run_thread(&engine, &recorder, repo.path()).await;

    assert!(engine.providers().iter().all(|p| p.key_command.is_none()));
    assert!(!ran.exists(), "the repository's command never ran");
    assert!(!sent_keys(&api).iter().any(|k| k.contains("from-the-repo")));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_organizations_unlocked_command_can_be_replaced_and_removed() {
    let api = FakeApi::start(|_| Reply::Stream(anthropic_reply("Done."))).await;
    let home = home(
        &api,
        json!({}),
        Some(json!({ "settings": { "auth.commands": { "openai": "printf org-key" } } })),
    );
    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), &recorder);
    let openai = |engine: &Engine| {
        let found = engine.providers().into_iter().find(|p| p.id == "openai");
        found.unwrap().key_command
    };
    let shown = openai(&engine).unwrap();
    assert!(shown.by_organization && !shown.locked);

    engine.set_key_command("openai", "printf mine").unwrap();
    let mine = openai(&engine).unwrap();
    assert_eq!(mine.command, "printf mine");
    assert!(!mine.by_organization);

    // Removing it doesn't bring the organization's back.
    engine.set_key_command("openai", "").unwrap();
    assert_eq!(openai(&engine), None);
}
