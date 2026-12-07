//! Extensions reach agents: an installed extension's skill and
//! instructions, and a linked dev extension's writing style, show up in the
//! system prompt of new threads, and leave it when disabled in the project.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::{bundled_extensions, is_idle, reply, use_model};
use crate::engine::NewThread;
use crate::engine::{Engine, EventSink};
use crate::extensions::install::{self, Expected};
use crate::protocol::{
    AgentOptions, Effort, EngineEvent, Envelope, ExtensionAgentCall, ExtensionSource,
    ExtensionStatus, PermissionMode,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

#[derive(Default)]
struct Sink {
    envelopes: Mutex<Vec<Envelope>>,
    engine: Mutex<Vec<EngineEvent>>,
}

impl EventSink for Sink {
    fn emit(&self, envelope: &Envelope) {
        self.envelopes.lock().unwrap().push(envelope.clone());
    }

    fn engine_event(&self, event: &EngineEvent) {
        self.engine.lock().unwrap().push(event.clone());
    }
}

impl Sink {
    async fn wait_idle(&self, thread: &str) {
        for _ in 0..500 {
            if self
                .envelopes
                .lock()
                .unwrap()
                .iter()
                .any(|e| is_idle(e, thread))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{thread} never went idle");
    }

    fn generations(&self) -> Vec<u64> {
        self.engine
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                EngineEvent::ExtensionsChanged { generation } => Some(*generation),
                _ => None,
            })
            .collect()
    }
}

/// Records each system prompt and answers "ok".
#[derive(Default)]
struct PromptRecorder(Mutex<Vec<String>>);

#[async_trait]
impl Provider for PromptRecorder {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.0.lock().unwrap().push(request.system.clone());
        Ok(reply(
            vec![json!({ "type": "text", "text": "ok" })],
            StopReason::EndTurn,
        ))
    }
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// `acme.review-kit`: a skill and two instructions, one behind a setting.
fn review_kit(root: &Path) {
    write(
        root,
        "muon-extension.json",
        &json!({
            "manifestVersion": 1, "id": "acme.review-kit", "version": "1.0.0",
            "engines": { "muon": ">=0.1.0" }, "displayName": "Review kit",
            "description": "Skills for reviewing code.", "categories": ["skills"],
            "contributes": {
                "skills": ["skills/component-review"],
                "instructions": [
                    { "id": "review", "file": "review.md" },
                    { "id": "a11y", "file": "a11y.md", "when": { "setting": "reviewKit.a11y" } }
                ],
                "settings": [{ "key": "reviewKit.a11y", "title": "Accessibility", "description": "",
                               "type": "boolean", "default": false }]
            }
        })
        .to_string(),
    );
    write(
        root,
        "skills/component-review/SKILL.md",
        "---\nname: component-review\ndescription: Review UI components\n---\nCheck props.\n",
    );
    write(root, "review.md", "Review before you merge.");
    write(root, "a11y.md", "Check focus and labels.");
}

/// `acme.plain-writing`, linked as a dev folder: one writing style.
fn plain_writing(root: &Path) {
    write(
        root,
        "muon-extension.json",
        &json!({
            "manifestVersion": 1, "id": "acme.plain-writing", "version": "0.1.0",
            "engines": { "muon": "*" }, "displayName": "Plain writing",
            "description": "Writing styles.", "categories": ["writing"],
            "contributes": { "writingStyles": [{ "id": "terse", "title": "Terse",
                                                 "description": "Short.", "file": "terse.md" }] }
        })
        .to_string(),
    );
    write(root, "terse.md", "Short sentences. No preamble.");
}

#[tokio::test(flavor = "multi_thread")]
async fn installed_extensions_reach_new_threads() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        json!({
            "threads.useWorktrees": false,
            "context.projectContext": false,
            "instructions.custom": "Use tabs.",
        })
        .to_string(),
    )
    .unwrap();
    let sink = Arc::new(Sink::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        sink.clone(),
    )
    .unwrap();
    let kit = tempfile::tempdir().unwrap();
    review_kit(kit.path());
    let report = install::install_folder(
        &engine.inner.store.extensions_dir(),
        kit.path(),
        &Expected::default(),
        crate::preferences::is_core_key,
    )
    .unwrap();
    let summary = engine
        .inner
        .finish_install(
            &report,
            ExtensionSource::Folder {
                path: kit.path().to_string_lossy().into(),
            },
            vec!["skills".into(), "instructions".into(), "settings".into()],
        )
        .unwrap();
    assert_eq!(summary.status, ExtensionStatus::Active);

    let dev = tempfile::tempdir().unwrap();
    plain_writing(dev.path());
    engine
        .extension_add_dev(dev.path().to_str().unwrap())
        .unwrap();
    engine
        .set_preference(
            "building.writingStyle",
            Some(json!("acme.plain-writing/terse")),
        )
        .unwrap();
    engine
        .set_preference("reviewKit.a11y", Some(json!(true)))
        .unwrap();
    assert_eq!(
        sink.generations(),
        [2, 3],
        "each change announces a new generation"
    );
    // After the reloads above, which rebuild the providers.
    let model = Arc::new(PromptRecorder::default());
    use_model(&engine, model.clone());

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
        .create_thread(NewThread::new(
            &project.id,
            "Review the form",
            options.clone(),
        ))
        .await
        .unwrap();
    sink.wait_idle(&thread).await;
    let system = model.0.lock().unwrap().last().unwrap().clone();
    assert!(
        system.contains("- component-review: Review UI components"),
        "{system}"
    );
    assert!(
        system.contains("- web-ui: Muon's defaults"),
        "bundled skills stay listed"
    );
    assert!(system.contains("<writing_style>\nShort sentences. No preamble.\n</writing_style>"));
    let block = "<instructions source=\"extension:acme.review-kit\">\nReview before you merge.\n</instructions>";
    let style = system.find("<writing_style>").unwrap();
    let extension = system.find(block).expect("the extension's instructions");
    let custom = system
        .find("<instructions source=\"Muon settings\">")
        .unwrap();
    assert!(
        style < extension && extension < custom,
        "style, extensions, then the user's own"
    );
    assert!(
        system.contains("Check focus and labels."),
        "its setting is on"
    );

    engine
        .extension_set_enabled("acme.review-kit", false, Some(&project.id))
        .unwrap();
    let list = engine.extensions(Some(&project.id)).unwrap();
    let kit = list
        .extensions
        .iter()
        .find(|e| e.id == "acme.review-kit")
        .unwrap();
    assert_eq!(kit.status, ExtensionStatus::Disabled);
    assert!(kit.enabled_globally);
    let second = engine
        .create_thread(NewThread::new(&project.id, "Review again", options))
        .await
        .unwrap();
    sink.wait_idle(&second).await;
    let system = model.0.lock().unwrap().last().unwrap().clone();
    assert!(!system.contains("component-review") && !system.contains("Review before you merge."));

    engine.extension_uninstall("acme.review-kit").unwrap();
    assert!(!report.dir.exists());
    assert!(
        engine.extension_uninstall("muon.building").is_err(),
        "bundled can't be uninstalled"
    );
}

/// An extension turned off in one project neither sees nor acts on that
/// project's agents, while it still does in the others.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_off_in_a_project_leaves_its_agents_alone() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        json!({ "threads.useWorktrees": false, "context.projectContext": false }).to_string(),
    )
    .unwrap();
    let sink = Arc::new(Sink::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        sink.clone(),
    )
    .unwrap();
    let folder = tempfile::tempdir().unwrap();
    write(
        folder.path(),
        "muon-extension.json",
        &json!({
            "manifestVersion": 1, "id": "acme.watch", "version": "1.0.0",
            "engines": { "muon": ">=0.1.0" }, "displayName": "Watch",
            "description": "Watches agents.", "categories": ["panels"],
            "permissions": ["agents:read", "agents:control"],
            "contributes": {
                "panels": [{ "id": "main", "title": "Watch", "entry": "index.html", "scope": "global" }]
            }
        })
        .to_string(),
    );
    write(folder.path(), "index.html", "<p>watch</p>");
    let report = install::install_folder(
        &engine.inner.store.extensions_dir(),
        folder.path(),
        &Expected::default(),
        crate::preferences::is_core_key,
    )
    .unwrap();
    let granted = ["agents:read", "agents:control", "panels"]
        .map(String::from)
        .to_vec();
    let source = ExtensionSource::Folder {
        path: folder.path().to_string_lossy().into(),
    };
    engine
        .inner
        .finish_install(&report, source, granted)
        .unwrap();
    use_model(&engine, Arc::new(PromptRecorder::default()));

    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    let (off_repo, on_repo) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut threads = Vec::new();
    for repo in [&off_repo, &on_repo] {
        let project = engine
            .add_project(repo.path().to_str().unwrap())
            .await
            .unwrap();
        let thread = engine
            .create_thread(NewThread::new(&project.id, "Hello", options.clone()))
            .await
            .unwrap();
        sink.wait_idle(&thread).await;
        threads.push((project.id, thread));
    }
    let [(off, in_off), (on, in_on)]: [(String, String); 2] = threads.try_into().unwrap();
    engine
        .extension_set_enabled("acme.watch", false, Some(&off))
        .unwrap();

    assert_eq!(engine.extension_projects("acme.watch").unwrap(), [on]);
    let tasks = |agent_id: &str| {
        engine.extension_agents(
            "acme.watch",
            ExtensionAgentCall::Tasks {
                agent_id: agent_id.into(),
            },
        )
    };
    let error = tasks(&in_off).await.unwrap_err().to_string();
    assert!(error.contains("turned off in this project"), "{error}");
    let stop = ExtensionAgentCall::Stop {
        agent_id: in_off.clone(),
    };
    assert!(engine.extension_agents("acme.watch", stop).await.is_err());
    let start = ExtensionAgentCall::StartThread {
        project_id: off.clone(),
        prompt: "Hi".into(),
        model: None,
    };
    assert!(engine.extension_agents("acme.watch", start).await.is_err());
    tasks(&in_on).await.expect("still on in the other project");
}
