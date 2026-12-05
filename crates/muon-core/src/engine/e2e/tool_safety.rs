//! What agents can reach without asking, end to end: builds ask with an
//! exact rule that says it runs project code, and the screenshot tool
//! refuses targets that would read the disk.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn builds_ask_with_an_exact_rule_and_screenshots_refuse_the_disk() {
    let model = Arc::new(ScriptedRun::new(|_, step| match step {
        0 => calling("b1", "bash", json!({"command": "make lint"})),
        1 => calling("s1", "screenshot", json!({"target": "file:///etc/passwd"})),
        _ => say("Done."),
    }));
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false, "threads.autoTitle": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, model);
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::AutoEdit,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Lint it", options))
        .await
        .unwrap();

    let asked = recorder
        .wait_for("permission request", |e| {
            matches!(e.event, AgentEvent::PermissionRequested { .. })
        })
        .await;
    let AgentEvent::PermissionRequested { request } = asked.event else {
        unreachable!()
    };
    assert_eq!(request.suggested_rule.as_deref(), Some("make lint"));
    assert!(request.rule_runs_project_code);
    engine
        .resolve_permission(&request.id, PermissionDecision::Deny)
        .unwrap();

    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    let events = recorder.events();
    let asks = events
        .iter()
        .filter(|e| matches!(e.event, AgentEvent::PermissionRequested { .. }))
        .count();
    assert_eq!(asks, 1, "the refused screenshot never asks");
    let screenshot = events.iter().find_map(|e| match &e.event {
        AgentEvent::ToolFinished { result } if result.call_id == "s1" => Some(result.clone()),
        _ => None,
    });
    let screenshot = screenshot.unwrap();
    assert!(!screenshot.ok);
    assert!(
        screenshot.output.contains("Can't screenshot"),
        "{}",
        screenshot.output
    );
}
