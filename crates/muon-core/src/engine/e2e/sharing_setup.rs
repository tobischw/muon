//! Setting up multiplayer (docs/multiplayer/ux.md §3–4): sharing and
//! joining turn shared projects on.

use std::sync::Arc;

use super::{bundled_extensions, git};
use crate::preferences::keys;
use crate::protocol::{Project, ProjectPolicy};
use crate::runners::{DesktopHost, Hub};

/// A desktop with one project, on settings that say nothing about multiplayer.
struct Desktop {
    _home: tempfile::TempDir,
    _repo: tempfile::TempDir,
    hub: Hub,
    desktop: DesktopHost,
    project: Project,
}

impl Desktop {
    async fn new(settings: serde_json::Value) -> Self {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
        let hub = Hub::open(
            home.path().to_path_buf(),
            bundled_extensions(),
            Arc::new(super::Recorder::default()),
        )
        .unwrap();
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q", "-b", "main"]).await;
        git(repo.path(), &["config", "user.email", "t@example.com"]).await;
        git(repo.path(), &["config", "user.name", "t"]).await;
        std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
        git(repo.path(), &["add", "-A"]).await;
        git(repo.path(), &["commit", "-qm", "init"]).await;
        let project = hub
            .local()
            .add_project(repo.path().to_str().unwrap())
            .await
            .unwrap();
        let desktop = DesktopHost::new(hub.clone());
        Self {
            _home: home,
            _repo: repo,
            hub,
            desktop,
            project,
        }
    }
}

fn quiet() -> serde_json::Value {
    serde_json::json!({
        "context.projectContext": false,
        "multiplayer.listen": "127.0.0.1:0",
    })
}

#[tokio::test]
async fn sharing_turns_shared_projects_on() {
    let mac = Desktop::new(quiet()).await;
    let engine = mac.hub.local();
    assert!(!engine.preference_on(keys::MULTIPLAYER_ENABLED));
    mac.desktop
        .share(&mac.project.id, ProjectPolicy::default())
        .await
        .unwrap();
    assert!(engine.preference_on(keys::MULTIPLAYER_ENABLED));
    // Turned off again in Settings, the next share turns it back on.
    engine
        .set_preference(keys::MULTIPLAYER_ENABLED, Some(false.into()))
        .unwrap();
    mac.desktop.unshare(&mac.project.id).await.unwrap();
    mac.desktop
        .share(&mac.project.id, ProjectPolicy::default())
        .await
        .unwrap();
    assert!(engine.preference_on(keys::MULTIPLAYER_ENABLED));
    mac.desktop.shutdown().await;
}

#[tokio::test]
async fn joining_turns_shared_projects_on_before_it_reaches_the_host() {
    let mac = Desktop::new(quiet()).await;
    // No host answers at this address: joining fails, but the person said yes.
    let refused = mac
        .hub
        .join_project(
            "7KQ4-XM2P-9DRT-Q3VB",
            Some("ws://127.0.0.1:9/chamber"),
            "Ana",
        )
        .await;
    assert!(refused.is_err());
    assert!(mac.hub.local().preference_on(keys::MULTIPLAYER_ENABLED));
}
