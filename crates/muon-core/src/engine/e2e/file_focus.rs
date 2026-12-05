//! Conversations about one file: the thread is named after it, the model is
//! told which file it's about, and its changes can be seen and discarded, both
//! in a worktree (against the base commit) and in a plain folder (against the
//! copy kept when the conversation started).

use super::*;
use crate::protocol::MessageMode;

/// Answers every message, and keeps what each first user message said.
#[derive(Default)]
struct Listener(Mutex<Vec<String>>);

#[async_trait]
impl Provider for Listener {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let first = request.messages[0]["content"].to_string();
        self.0.lock().unwrap().push(first);
        Ok(reply(
            vec![json!({ "type": "text", "text": "On it." })],
            StopReason::EndTurn,
        ))
    }
}

fn options() -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::AutoEdit,
    }
}

async fn open_engine(settings: &str) -> (tempfile::TempDir, Arc<Recorder>, Engine) {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    (home, recorder, engine)
}

async fn wait_idle(recorder: &Recorder, thread: &str) {
    recorder
        .wait_for("the turn's end", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
}

/// Waits for the thread to emit `wanted` (events reach the sink asynchronously).
async fn expect_event(recorder: &Recorder, thread: &str, wanted: AgentEvent) {
    let wanted = serde_json::to_value(&wanted).unwrap();
    recorder
        .wait_for(&wanted.to_string(), |e| {
            e.agent_id == thread && serde_json::to_value(&e.event).unwrap() == wanted
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_about_a_file_in_its_worktree() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    std::fs::create_dir(repo.path().join("src")).unwrap();
    std::fs::write(repo.path().join("src/app.ts"), "hello\n").unwrap();
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;
    let (_home, recorder, engine) = open_engine(r#"{ "context.projectContext": false }"#).await;
    let model = Arc::new(Listener::default());
    use_model(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();

    let thread = engine
        .create_thread(NewThread {
            focus_file: Some("src/app.ts".to_owned()),
            ..NewThread::new(&project.id, "Shout", options())
        })
        .await
        .unwrap();
    wait_idle(&recorder, &thread).await;

    let agent = engine.inner.agent(&thread).unwrap();
    assert_eq!(agent.title(), "app.ts");
    expect_event(
        &recorder,
        &thread,
        AgentEvent::FileFocused {
            path: "src/app.ts".into(),
        },
    )
    .await;
    let asked = model.0.lock().unwrap()[0].clone();
    assert!(asked.contains("Focus file: src/app.ts"), "{asked}");
    assert!(asked.contains("Shout"), "{asked}");

    // Changes show against the base commit, and discarding restores it.
    let file = agent.cwd().join("src/app.ts");
    std::fs::write(&file, "HELLO\n").unwrap();
    let versions = engine.file_versions(&thread, "src/app.ts").await.unwrap();
    assert_eq!(
        (versions.original.as_str(), versions.modified.as_str()),
        ("hello\n", "HELLO\n")
    );
    engine
        .discard_file_changes(&thread, "src/app.ts")
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "hello\n");
    expect_event(
        &recorder,
        &thread,
        AgentEvent::FileDiscarded {
            path: "src/app.ts".into(),
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_about_a_file_in_a_plain_folder() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("notes.txt"), "one\n").unwrap();
    let (_home, recorder, engine) = open_engine(r#"{ "context.projectContext": false }"#).await;
    let model = Arc::new(Listener::default());
    use_model(&engine, model.clone());
    let project = engine
        .add_project(folder.path().to_str().unwrap())
        .await
        .unwrap();
    assert!(!project.is_git);

    // An ordinary thread, then a message that makes a file its subject.
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Hi", options()))
        .await
        .unwrap();
    wait_idle(&recorder, &thread).await;
    engine
        .send_message(
            &thread,
            NewMessage {
                focus_file: Some("notes.txt".to_owned()),
                ..NewMessage::new("Add a line", MessageMode::Steer)
            },
        )
        .unwrap();
    expect_event(
        &recorder,
        &thread,
        AgentEvent::FileFocused {
            path: "notes.txt".into(),
        },
    )
    .await;

    // The file as the conversation found it is what changes are measured from.
    let file = folder.path().join("notes.txt");
    std::fs::write(&file, "one\ntwo\n").unwrap();
    let versions = engine.file_versions(&thread, "notes.txt").await.unwrap();
    assert_eq!(
        (versions.original.as_str(), versions.modified.as_str()),
        ("one\n", "one\ntwo\n")
    );
    engine
        .discard_file_changes(&thread, "notes.txt")
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\n");

    // A file no conversation was about has nothing to go back to.
    std::fs::write(folder.path().join("other.txt"), "x\n").unwrap();
    assert!(
        engine
            .discard_file_changes(&thread, "other.txt")
            .await
            .is_err()
    );
}
