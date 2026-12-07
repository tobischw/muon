//! Keeping a sharing Mac awake (`multiplayer.keepAwake`): while someone is
//! connected to what it shares or an agent in a shared project works, and
//! not otherwise. What holds the assertion (`caffeinate`) is the app's; this
//! checks when it's wanted.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::chamber::init_repo;
use super::sharing_setup::{Desktop, let_in, quiet};
use super::{reply, use_model};
use crate::engine::NewThread;
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentOptions, AgentStatus, Effort, PermissionMode, ProjectPolicy,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

async fn until(what: &str, mac: &Desktop, awake: bool) {
    for _ in 0..1000 {
        if mac.desktop.stays_awake().await == awake {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never: {what}");
}

#[tokio::test]
async fn a_sharing_mac_stays_awake_while_someone_is_connected() {
    let mac = Desktop::new(quiet()).await;
    assert!(!mac.desktop.stays_awake().await, "nothing is shared");
    mac.desktop
        .share(&mac.project.id, ProjectPolicy::default())
        .await
        .unwrap();
    assert!(!mac.desktop.stays_awake().await, "nobody is here");

    let url = mac.desktop.addresses().await.pop().unwrap();
    let session = let_in(&mac, &url).await;
    assert!(mac.desktop.stays_awake().await);
    let engine = mac.hub.local();
    engine
        .set_preference(keys::MULTIPLAYER_KEEP_AWAKE, Some(false.into()))
        .unwrap();
    assert!(!mac.desktop.stays_awake().await, "the setting is off");
    engine
        .set_preference(keys::MULTIPLAYER_KEEP_AWAKE, None)
        .unwrap();
    assert!(mac.desktop.stays_awake().await, "on by default");

    drop(session);
    until("the member's session ends", &mac, false).await;
    mac.desktop.shutdown().await;
}

/// Answers once let go, so its turn keeps thinking until then.
#[derive(Default)]
struct Held(Notify);

#[async_trait]
impl Provider for Held {
    async fn stream(
        &self,
        _request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        tokio::select! {
            () = self.0.notified() => {}
            () = cancel.cancelled() => {}
        }
        Ok(reply(
            vec![json!({ "type": "text", "text": "ok" })],
            StopReason::EndTurn,
        ))
    }
}

#[tokio::test]
async fn a_sharing_mac_stays_awake_while_agents_work_in_what_it_shares() {
    let mac = Desktop::new(quiet()).await;
    let model = Arc::new(Held::default());
    use_model(mac.hub.local(), model.clone());
    mac.desktop
        .share(&mac.project.id, ProjectPolicy::default())
        .await
        .unwrap();
    let start = |project: String| NewThread {
        project_id: project,
        prompt: "hello".into(),
        options: AgentOptions {
            model: "test".into(),
            effort: Effort::Low,
            mode: PermissionMode::AutoEdit,
        },
        attachments: Vec::new(),
        share_with: Vec::new(),
        focus_file: None,
    };

    // An agent in a project that isn't shared doesn't count.
    let repo = tempfile::tempdir().unwrap();
    init_repo(repo.path()).await;
    let other = mac
        .hub
        .local()
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let thread = mac
        .hub
        .local()
        .create_thread(start(other.id))
        .await
        .unwrap();
    let thinking = || {
        mac.hub.snapshot().events.iter().any(|e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Thinking,
                        ..
                    }
                )
        })
    };
    for _ in 0..1000 {
        if thinking() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(thinking(), "the other project's agent never started");
    assert!(!mac.desktop.stays_awake().await);
    model.0.notify_one();

    mac.hub
        .local()
        .create_thread(start(mac.project.id.clone()))
        .await
        .unwrap();
    until("the shared project's agent works", &mac, true).await;
    model.0.notify_one();
    until("its turn ends", &mac, false).await;
    mac.desktop.shutdown().await;
}
