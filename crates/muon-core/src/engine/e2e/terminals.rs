//! The user's own terminal, end to end: hidden from the thread's agent until
//! the user shares it; shared, the agent hears so at its next step, reads
//! what the user ran there and types a line into it, which asks even in
//! Auto-allow; unshared, it hears that too and the terminal is hidden again.
//! Sharing and unsharing between two steps tells the agent nothing.

use super::*;
use crate::protocol::{MessageMode, ProcessStatus};

const HELLO: &str = "Hello";
const FIRST: &str = "Check my terminal";
const SECOND: &str = "Check it again and say hi in it";
const THIRD: &str = "And once more";
/// What the user ran in their terminal before anything was shared.
const USERS_OUTPUT: &str = "printed-by-the-user";
const TYPED: &str = "echo typed-by-the-agent";

/// Reads the terminal once per message, and in [`SECOND`] also types into
/// it. Keeps every request's messages.
#[derive(Default)]
struct TerminalModel {
    terminal: Mutex<String>,
    seen: Mutex<Vec<String>>,
}

#[async_trait]
impl Provider for TerminalModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let messages = &request.messages;
        self.seen
            .lock()
            .unwrap()
            .push(Value::Array(messages.clone()).to_string());
        let id = self.terminal.lock().unwrap().clone();
        let at = |prompt: &str| {
            messages
                .iter()
                .rposition(|m| m.to_string().contains(prompt))
        };
        let Some((prompt, start)) = [THIRD, SECOND, FIRST]
            .into_iter()
            .find_map(|prompt| at(prompt).map(|start| (prompt, start)))
        else {
            return Ok(say("Hi."));
        };
        let step = messages[start..]
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        let read = || {
            let call = format!("read-{}", prompt.len());
            calling(&call, "process_output", json!({ "id": id, "since": 0 }))
        };
        Ok(match (prompt, step) {
            (_, 0) => read(),
            (SECOND, 1) => calling("type", "terminal_input", json!({ "id": id, "line": TYPED })),
            _ => say("Done."),
        })
    }
}

/// The result of tool call `call_id`, as the transcript has it.
fn result_of(recorder: &Recorder, call_id: &str) -> crate::protocol::ToolResult {
    recorder
        .events()
        .into_iter()
        .find_map(|e| match e.event {
            AgentEvent::ToolFinished { result } if result.call_id == call_id => Some(result),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no result for {call_id}"))
}

fn sharing_events(recorder: &Recorder) -> Vec<bool> {
    recorder
        .events()
        .into_iter()
        .filter_map(|e| match e.event {
            AgentEvent::TerminalShared { shared, .. } => Some(shared),
            _ => None,
        })
        .collect()
}

/// Wait until what the terminal printed (as the user's view reads it) has `text`.
async fn printed(engine: &Engine, id: &str, text: &str) {
    for _ in 0..200 {
        let log = engine.process_output(id).unwrap();
        if format!("{}{}", log.head, log.tail).contains(text) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the terminal never printed {text:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn shared_terminals_reach_the_agent_and_others_never_do() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(TerminalModel::default());
    use_model(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        // Auto-allow: typing into the user's shell still asks.
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, HELLO, options))
        .await
        .unwrap();
    wait_for_turns(&recorder, &thread, 1).await;

    // The user opens a terminal and runs something in it.
    let terminal = engine.open_terminal(&thread).unwrap();
    let id = terminal.id.clone();
    assert!(terminal.terminal && !terminal.shared);
    *model.terminal.lock().unwrap() = id.clone();
    engine
        .write_process_input(&id, &format!("echo {USERS_OUTPUT}\n"))
        .await
        .unwrap();
    printed(&engine, &id, &format!("\n{USERS_OUTPUT}")).await;

    // Not shared: the agent can't find it.
    let ask = |text: &str| engine.send_message(&thread, NewMessage::new(text, MessageMode::Queue));
    ask(FIRST).unwrap();
    wait_for_turns(&recorder, &thread, 2).await;
    let hidden = result_of(&recorder, &format!("read-{}", FIRST.len()));
    assert!(!hidden.ok, "{}", hidden.output);
    assert!(!hidden.output.contains(USERS_OUTPUT));

    // Shared: a quiet event, the record says so, and the agent hears at its next step.
    engine.share_terminal(&id, true).unwrap();
    // Events reach the recorder from the emitter's own thread, a moment later.
    recorder
        .wait_for("the sharing event", |e| {
            matches!(e.event, AgentEvent::TerminalShared { .. })
        })
        .await;
    assert_eq!(sharing_events(&recorder), [true]);
    let listed = engine.list_processes(Some(&thread));
    assert!(listed.iter().any(|p| p.id == id && p.shared));
    ask(SECOND).unwrap();
    let asked = recorder
        .wait_for("permission to type", |e| {
            matches!(e.event, AgentEvent::PermissionRequested { .. })
        })
        .await;
    let AgentEvent::PermissionRequested { request } = asked.event else {
        unreachable!()
    };
    assert_eq!(request.title, "Type into your terminal");
    assert_eq!(request.detail.as_deref(), Some(TYPED));
    assert_eq!(request.suggested_rule, None, "never always allowed");
    engine
        .resolve_permission(&request.id, PermissionDecision::AllowOnce)
        .unwrap();
    wait_for_turns(&recorder, &thread, 3).await;
    let read = result_of(&recorder, &format!("read-{}", SECOND.len()));
    assert!(read.ok, "{}", read.output);
    assert!(
        read.output.starts_with("The user's terminal"),
        "{}",
        read.output
    );
    assert!(read.output.contains(USERS_OUTPUT), "{}", read.output);
    assert!(result_of(&recorder, "type").ok);
    printed(&engine, &id, "\ntyped-by-the-agent").await;

    // Unshared: hidden again, and the agent hears that too.
    engine.share_terminal(&id, false).unwrap();
    ask(THIRD).unwrap();
    wait_for_turns(&recorder, &thread, 4).await;
    let hidden = result_of(&recorder, &format!("read-{}", THIRD.len()));
    assert!(!hidden.ok, "{}", hidden.output);
    assert_eq!(sharing_events(&recorder), [true, false]);

    // What the model saw: nothing of the terminal before it was shared, then the notes.
    let seen = model.seen.lock().unwrap().clone();
    let before_sharing: Vec<&String> = seen.iter().filter(|s| !s.contains(SECOND)).collect();
    assert!(before_sharing.iter().all(|s| !s.contains(USERS_OUTPUT)));
    let shared_note = format!("[Muon] Terminal {id}: the user shared their own terminal");
    let stopped_note = format!("[Muon] Terminal {id}: the user stopped sharing");
    let first_of_second = seen.iter().find(|s| s.contains(SECOND)).unwrap();
    assert!(first_of_second.contains(&shared_note), "{first_of_second}");
    let last = seen.last().unwrap();
    assert!(last.contains(&stopped_note), "{last}");
    assert_eq!(last.matches("[Muon] Terminal").count(), 2, "{last}");

    // Shared and unshared before the agent's next step: nothing to tell it.
    engine.share_terminal(&id, true).unwrap();
    engine.share_terminal(&id, false).unwrap();
    assert!(
        engine
            .inner
            .notes
            .waiting()
            .get(&thread)
            .is_none_or(Vec::is_empty)
    );

    engine.stop_process(&id).await.unwrap();
    let ended = engine.list_processes(Some(&thread));
    let ended = ended.iter().find(|p| p.id == id).unwrap();
    assert_eq!(ended.status, ProcessStatus::Killed);
    assert!(engine.share_terminal(&id, true).is_err());
}
