//! Extension commands end to end: a linked extension's shell commands run
//! where they say with Muon's variables set, and its prompt commands reach
//! the active thread or start one.

use super::*;

/// Answers every message with a short reply.
struct Replies;

#[async_trait]
impl Provider for Replies {
    async fn stream(
        &self,
        _request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        Ok(reply(
            vec![json!({ "type": "text", "text": "Reviewed." })],
            StopReason::EndTurn,
        ))
    }
}

fn user_messages(recorder: &Recorder, thread: &str) -> Vec<String> {
    recorder
        .events()
        .into_iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match e.event {
            AgentEvent::UserMessage { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn shell_commands_run_where_they_say_and_prompts_reach_a_thread() {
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
        r#"{ "context.projectContext": false }"#,
    )
    .unwrap();
    let extension = tempfile::tempdir().unwrap();
    let manifest = json!({
        "manifestVersion": 1,
        "id": "acme.tools",
        "version": "1.0.0",
        "engines": { "muon": ">=0.1.0" },
        "displayName": "Tools",
        "description": "Commands for tests.",
        "categories": ["tools"],
        "publisher": { "displayName": "Acme" },
        "contributes": { "commands": [
            { "id": "where", "title": "Where", "shell": "echo \"$(pwd -P)|$MUON_THREAD|$MUON_PROJECT|$MUON_EXTENSION_PATH\"" },
            { "id": "root", "title": "Root", "shell": "pwd -P; exit 3", "cwd": "project" },
            { "id": "review", "title": "Review", "prompt": "Review this branch" },
        ] },
    });
    std::fs::write(
        extension.path().join("muon-extension.json"),
        manifest.to_string(),
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    engine
        .extension_add_dev(extension.path().to_str().unwrap())
        .unwrap();
    use_model(&engine, Arc::new(Replies));
    let ext = "acme.tools";

    // Without a thread, only project commands run.
    let error = engine
        .extension_run_command(ext, "where", None, Some(&project.id))
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("Select a thread first"),
        "{error}"
    );
    let out = engine
        .extension_run_command(ext, "root", None, Some(&project.id))
        .await
        .unwrap();
    assert_eq!(
        (out.exit_code, out.output.as_str()),
        (Some(3), format!("{}\n", project.path).as_str())
    );

    // A prompt with no active thread starts one.
    let thread = engine
        .extension_run_prompt(ext, "review", None, Some(&project.id))
        .await
        .unwrap();
    let idle = |e: &Envelope| {
        e.agent_id == thread
            && matches!(
                e.event,
                AgentEvent::Status {
                    status: AgentStatus::Idle,
                    ..
                }
            )
    };
    recorder.wait_for("the first turn's end", idle).await;
    assert_eq!(user_messages(&recorder, &thread), ["Review this branch"]);

    // In the thread, commands run in its worktree.
    let out = engine
        .extension_run_command(ext, "where", Some(&thread), None)
        .await
        .unwrap();
    let worktree = engine
        .inner
        .agent(&thread)
        .unwrap()
        .cwd()
        .canonicalize()
        .unwrap();
    let extension_path = extension.path().canonicalize().unwrap();
    let expected = format!(
        "{}|{thread}|{}|{}\n",
        worktree.display(),
        project.path,
        extension_path.display()
    );
    assert_eq!((out.exit_code, out.output), (Some(0), expected));
    assert!(!out.timed_out);

    // A prompt with an active thread goes to it.
    let again = engine
        .extension_run_prompt(ext, "review", Some(&thread), None)
        .await
        .unwrap();
    assert_eq!(again, thread);
    for _ in 0..500 {
        if user_messages(&recorder, &thread).len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        user_messages(&recorder, &thread),
        ["Review this branch", "Review this branch"]
    );

    let wrong_kind = engine
        .extension_run_prompt(ext, "root", Some(&thread), None)
        .await
        .unwrap_err();
    assert!(
        wrong_kind.to_string().contains("isn't a prompt command"),
        "{wrong_kind}"
    );
    let unknown = engine
        .extension_run_command(ext, "nope", Some(&thread), None)
        .await
        .unwrap_err();
    assert!(
        unknown
            .to_string()
            .contains("No active extension has the command acme.tools.nope")
    );
    engine.shutdown();
}
