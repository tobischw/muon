//! Project memory end to end: `remember` saves private entries at once and
//! dedupes them, a shared save asks (even in Auto-allow) and writes
//! MEMORY.md into the project's checkout rather than the worktree, "Always
//! allow" covers the next one, `replaces` updates in place, an open thread
//! hears about changes (also hand edits) at its next step, and a new
//! thread's prompt lists the entries.

use super::*;
use crate::protocol::{MemoryScope, MessageMode};

const REMEMBERING: &str = "Remember how we work";
const OTHER: &str = "Look around";

/// A request a thread sent: its system prompt and messages.
struct Seen {
    system: String,
    messages: String,
}

/// Scripts the thread whose first message is [`REMEMBERING`]; answers every
/// other with "ok". Records every thread's requests.
#[derive(Default)]
struct MemoryModel {
    seen: Mutex<Vec<Seen>>,
}

impl MemoryModel {
    fn seen_by(&self, first_message: &str) -> Vec<Seen> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.messages.contains(first_message))
            .map(|s| Seen {
                system: s.system.clone(),
                messages: s.messages.clone(),
            })
            .collect()
    }
}

fn remember(id: &str, input: Value) -> ModelResponse {
    reply(vec![tool_use(id, "remember", input)], StopReason::ToolUse)
}

#[async_trait]
impl Provider for MemoryModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let messages = serde_json::to_string(&request.messages).unwrap();
        let scripted = request.messages[0].to_string().contains(REMEMBERING);
        self.seen.lock().unwrap().push(Seen {
            system: request.system.clone(),
            messages,
        });
        let steps = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        let say = |text: &str| {
            reply(
                vec![json!({ "type": "text", "text": text })],
                StopReason::EndTurn,
            )
        };
        if !scripted {
            return Ok(say("ok"));
        }
        Ok(match steps {
            0 => remember(
                "m1",
                json!({ "text": "Prefers short replies", "scope": "private" }),
            ),
            1 => remember(
                "m2",
                json!({ "text": "prefers  SHORT replies", "scope": "private" }),
            ),
            2 => remember(
                "m3",
                json!({ "text": "We deploy with fly", "scope": "shared" }),
            ),
            3 => remember(
                "m4",
                json!({ "text": "We deploy with fly.io", "scope": "shared", "replaces": "We deploy with fly" }),
            ),
            _ => say("Noted."),
        })
    }
}

fn memory_events(events: &[Envelope], agent: &str) -> Vec<AgentEvent> {
    events
        .iter()
        .filter(|e| e.agent_id == agent && matches!(e.event, AgentEvent::MemoryChanged { .. }))
        .map(|e| e.event.clone())
        .collect()
}

async fn wait_for_requests(model: &MemoryModel, first_message: &str, count: usize) {
    for _ in 0..500 {
        if model.seen_by(first_message).len() >= count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{first_message} never sent request {count}");
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_remember_in_both_scopes_and_threads_hear_about_it() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "context.projectContext": false, "threads.autoTitle": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(MemoryModel::default());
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

    // A thread that's open while the other one remembers.
    let other = engine
        .create_thread(NewThread::new(&project.id, OTHER, options.clone()))
        .await
        .unwrap();
    recorder
        .wait_for("other idle", |e| is_idle(e, &other))
        .await;

    let thread = engine
        .create_thread(NewThread::new(&project.id, REMEMBERING, options.clone()))
        .await
        .unwrap();
    // Shared memory asks even in Auto-allow.
    let asked = recorder
        .wait_for("shared memory permission", |e| {
            matches!(e.event, AgentEvent::PermissionRequested { .. })
        })
        .await;
    let AgentEvent::PermissionRequested { request } = asked.event else {
        unreachable!()
    };
    assert_eq!(request.title, "Remember in MEMORY.md");
    assert_eq!(request.detail.as_deref(), Some("We deploy with fly"));
    assert_eq!(
        request.suggested_rule.as_deref(),
        Some(crate::permissions::SHARED_MEMORY_RULE_LABEL)
    );
    engine
        .resolve_permission(&request.id, PermissionDecision::AllowAlways)
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    let events = recorder.events();

    // "Always allow" covered the update: one prompt in all.
    let prompts = events
        .iter()
        .filter(|e| matches!(e.event, AgentEvent::PermissionRequested { .. }))
        .count();
    assert_eq!(prompts, 1);

    // The duplicate changed nothing; the save and the update are events.
    let changes = memory_events(&events, &thread);
    assert_eq!(changes.len(), 3, "{changes:#?}");
    assert!(matches!(&changes[0], AgentEvent::MemoryChanged {
        scope: MemoryScope::Private, text: Some(t), previous: None,
    } if t == "Prefers short replies"));
    assert!(matches!(&changes[2], AgentEvent::MemoryChanged {
        scope: MemoryScope::Shared, text: Some(t), previous: Some(p),
    } if t == "We deploy with fly.io" && p == "We deploy with fly"));
    let requests = model.seen_by(REMEMBERING);
    assert!(requests[2].messages.contains("already in memory"));

    // MEMORY.md is in the project's checkout, not the thread's worktree, and isn't committed.
    let shared = std::fs::read_to_string(repo.path().join("MEMORY.md")).unwrap();
    assert_eq!(shared, "# Memory\n\n- We deploy with fly.io\n");
    let worktree = events
        .iter()
        .find_map(|e| match &e.event {
            AgentEvent::Spawned { agent } if agent.id == thread => Some(agent.cwd.clone()),
            _ => None,
        })
        .unwrap();
    assert_ne!(std::path::Path::new(&worktree), repo.path());
    assert!(!std::path::Path::new(&worktree).join("MEMORY.md").exists());
    let private = home
        .path()
        .join("projects")
        .join(&project.id)
        .join("memory.md");
    assert_eq!(
        std::fs::read_to_string(private).unwrap(),
        "# Memory\n\n- Prefers short replies\n"
    );
    assert_eq!(
        engine.project_memory(&project.id).unwrap(),
        crate::protocol::ProjectMemory {
            shared: vec!["We deploy with fly.io".into()],
            private: vec!["Prefers short replies".into()],
        }
    );

    // The open thread hears about every change at its next step, its prompt unchanged.
    let before = model.seen_by(OTHER).len();
    engine
        .send_message(&other, NewMessage::new("And now?", MessageMode::Steer))
        .unwrap();
    wait_for_requests(&model, OTHER, before + 1).await;
    let seen = model.seen_by(OTHER);
    let next = &seen[before];
    assert!(next.messages.contains("[Muon] Project memory changed"));
    assert!(
        next.messages
            .contains("Added (private): Prefers short replies")
    );
    assert!(
        next.messages
            .contains("Updated (shared): We deploy with fly.io (was: We deploy with fly)")
    );
    assert_eq!(next.system, seen[0].system, "the system prompt stays put");
    recorder
        .wait_for("other idle again", |e| {
            is_idle(e, &other) && e.seq > asked.seq
        })
        .await;

    // A hand edit reaches it too, at its next turn.
    std::fs::write(
        repo.path().join("MEMORY.md"),
        "# Memory\n\n- We deploy with fly.io\n- Main is protected\n",
    )
    .unwrap();
    let before = model.seen_by(OTHER).len();
    engine
        .send_message(
            &other,
            NewMessage::new("Anything else?", MessageMode::Steer),
        )
        .unwrap();
    wait_for_requests(&model, OTHER, before + 1).await;
    let after_edit = &model.seen_by(OTHER)[before];
    assert!(
        after_edit
            .messages
            .contains("Added (shared): Main is protected")
    );

    // A new thread starts with both scopes in its prompt.
    let fresh = engine
        .create_thread(NewThread::new(&project.id, "Fresh start", options))
        .await
        .unwrap();
    recorder
        .wait_for("fresh idle", |e| is_idle(e, &fresh))
        .await;
    let system = &model.seen_by("Fresh start")[0].system;
    assert!(system.contains("<project_memory>"));
    assert!(system.contains(
        "Shared (MEMORY.md, seen by the team):\n- We deploy with fly.io\n- Main is protected"
    ));
    assert!(system.contains("Private (this user only):\n- Prefers short replies"));

    // The user's own changes (the Project panel, Undo) need no approval.
    let memory = engine
        .remove_memory(&project.id, MemoryScope::Shared, "Main is protected")
        .unwrap();
    assert_eq!(memory.shared, ["We deploy with fly.io"]);
    assert!(
        engine
            .save_memory(
                &project.id,
                MemoryScope::Private,
                "sk-ant-api03-abcdefghijklmnop1234567890ABCD",
                None
            )
            .is_err(),
        "secrets are refused"
    );
}
