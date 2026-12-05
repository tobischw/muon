//! Pinned widgets go away: their agent removes them, or the user dismisses them.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::{Recorder, ScriptedRun, bundled_extensions, calling, is_idle, say, use_model};
use crate::engine::{Engine, NewMessage, NewThread};
use crate::protocol::{
    AgentEvent, AgentOptions, AgentStatus, Effort, Envelope, MessageMode, PermissionMode,
};

/// A pinned launch bar.
fn launch_bar() -> serde_json::Value {
    json!({
        "id": "launch",
        "title": "Dev server",
        "pin": true,
        "body": [{"type": "button", "label": "Start", "action": {"kind": "run", "command": "npm run dev"}}]
    })
}

fn remove_launch_bar() -> serde_json::Value {
    json!({"id": "launch", "remove": true})
}

struct Pins {
    _repo: tempfile::TempDir,
    home: tempfile::TempDir,
    engine: Engine,
    recorder: Arc<Recorder>,
    thread: String,
}

fn open(home: &std::path::Path, recorder: Arc<Recorder>, model: Arc<ScriptedRun>) -> Engine {
    let engine = Engine::open(home.to_path_buf(), bundled_extensions(), recorder).unwrap();
    use_model(&engine, model);
    engine
}

/// A thread in a plain folder running `model`; its first turn has started.
async fn start(model: Arc<ScriptedRun>) -> Pins {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false, "threads.autoTitle": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), recorder.clone(), model);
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
        .create_thread(NewThread::new(&project.id, "Start the app", options))
        .await
        .unwrap();
    Pins {
        _repo: repo,
        home,
        engine,
        recorder,
        thread,
    }
}

impl Pins {
    async fn idle(&self) {
        let thread = &self.thread;
        self.recorder
            .wait_for("thread idle", |e| is_idle(e, thread))
            .await;
    }
}

/// The agents a widget was dismissed for, once per dismissal.
fn dismissed<'a>(events: &'a [Envelope], widget: &str) -> Vec<&'a str> {
    events
        .iter()
        .filter(|e| is_dismissal(e, widget))
        .map(|e| e.agent_id.as_str())
        .collect()
}

fn is_dismissal(e: &Envelope, widget: &str) -> bool {
    matches!(&e.event, AgentEvent::WidgetDismissed { widget_id } if widget_id == widget)
}

fn tool_result(events: &[Envelope], call_id: &str) -> crate::protocol::ToolResult {
    events
        .iter()
        .find_map(|e| match &e.event {
            AgentEvent::ToolFinished { result } if result.call_id == call_id => {
                Some(result.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no result for {call_id}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_remove_their_pinned_widgets() {
    let model = Arc::new(ScriptedRun::new(|_, step| match step {
        0 => calling("s1", "show_widget", launch_bar()),
        1 => calling("s2", "show_widget", remove_launch_bar()),
        _ => say("Stopped the server."),
    }));
    let pins = start(model).await;
    pins.idle().await;
    let events = pins.recorder.events();

    let removed = tool_result(&events, "s2");
    assert!(removed.ok, "{}", removed.output);
    assert_eq!(removed.output, "Removed widget launch.");
    assert_eq!(dismissed(&events, "launch"), [pins.thread.as_str()]);
    // It's gone: its buttons no longer run, and there's nothing left to dismiss.
    let refused = pins
        .engine
        .run_widget_command(&pins.thread, "launch", "npm run dev")
        .await;
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("no widget launch")
    );
    assert!(pins.engine.dismiss_widget(&pins.thread, "launch").is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_agent_that_showed_a_widget_removes_it() {
    let model = Arc::new(ScriptedRun::new(|request, step| {
        if request.system.starts_with("You are a Muon subagent") {
            return match step {
                0 => calling("sub1", "show_widget", remove_launch_bar()),
                // Reports what the removal returned.
                _ => say(request.messages.last().unwrap()["content"][0]["content"]
                    .as_str()
                    .unwrap_or_default()),
            };
        }
        match step {
            0 => calling("s1", "show_widget", launch_bar()),
            1 => calling(
                "t1",
                "task",
                json!({"description": "Tidy up", "prompt": "remove the launch bar"}),
            ),
            _ => say("Done."),
        }
    }));
    let pins = start(model).await;
    pins.idle().await;
    let events = pins.recorder.events();

    let report = tool_result(&events, "t1").output;
    assert!(
        report.contains("Widget launch belongs to another agent."),
        "{report}"
    );
    assert!(dismissed(&events, "launch").is_empty());
    // Still there for the user to dismiss.
    assert!(pins.engine.dismiss_widget(&pins.thread, "launch").is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_agent_hears_when_the_user_dismisses_a_widget() {
    let model = Arc::new(ScriptedRun::new(|_, step| match step {
        0 => calling("s1", "show_widget", launch_bar()),
        1 => calling(
            "s2",
            "show_widget",
            json!({"id": "summary", "body": [{"type": "text", "text": "Ready"}]}),
        ),
        _ => say("Ok."),
    }));
    let pins = start(model.clone()).await;
    pins.idle().await;
    let (engine, thread) = (&pins.engine, &pins.thread);

    let unpinned = engine.dismiss_widget(thread, "summary").unwrap_err();
    assert!(unpinned.to_string().contains("Only pinned widgets"));
    engine.dismiss_widget(thread, "launch").unwrap();
    let event = pins
        .recorder
        .wait_for("the dismissal", |e| is_dismissal(e, "launch"))
        .await;
    assert_eq!(&event.agent_id, thread);
    assert!(engine.dismiss_widget(thread, "launch").is_err(), "once");

    engine
        .send_message(thread, NewMessage::new("Next", MessageMode::Steer))
        .unwrap();
    let note = "The user dismissed the pinned widget \\\"Dev server\\\" (launch).";
    for _ in 0..500 {
        if model.requests().iter().any(|r| r.contains(note)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        model.requests().iter().any(|r| r.contains(note)),
        "{:#?}",
        model.requests()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dismissed_widget_stays_gone_after_a_restart() {
    let model = || {
        Arc::new(ScriptedRun::new(|_, step| match step {
            0 => calling("s1", "show_widget", launch_bar()),
            1 => calling(
                "s2",
                "show_widget",
                json!({"id": "status", "pin": true, "body": [{"type": "badge", "text": "Up"}]}),
            ),
            _ => say("Ok."),
        }))
    };
    let pins = start(model()).await;
    pins.idle().await;
    pins.engine.dismiss_widget(&pins.thread, "launch").unwrap();
    pins.engine.shutdown();
    let Pins {
        home,
        engine,
        thread,
        _repo,
        ..
    } = pins;
    drop(engine);

    let reopened = open(home.path(), Arc::new(Recorder::default()), model());
    assert_eq!(dismissed(&reopened.snapshot(), "launch"), [thread.as_str()]);
    // Rebuilt from the history: the dismissed one is gone, the other still there.
    let gone = reopened.dismiss_widget(&thread, "launch").unwrap_err();
    assert!(gone.to_string().contains("no widget launch"), "{gone}");
    reopened.dismiss_widget(&thread, "status").unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_widget_the_agent_waits_on_cant_be_dismissed() {
    let model = Arc::new(ScriptedRun::new(|_, step| match step {
        0 => calling(
            "s1",
            "show_widget",
            json!({
                "id": "name",
                "pin": true,
                "wait": true,
                "body": [
                    {"type": "text_input", "id": "name", "label": "Name"},
                    {"type": "button", "label": "Save", "action": {"kind": "submit"}}
                ]
            }),
        ),
        _ => say("Saved."),
    }));
    let pins = start(model).await;
    let (engine, recorder, thread) = (&pins.engine, &pins.recorder, &pins.thread);
    recorder
        .wait_for("waiting", |e| {
            &e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Waiting,
                        ..
                    }
                )
        })
        .await;

    let refused = engine.dismiss_widget(thread, "name").unwrap_err();
    assert!(refused.to_string().contains("waiting"), "{refused}");
    assert!(dismissed(&recorder.events(), "name").is_empty());

    let mut values = serde_json::Map::new();
    values.insert("name".into(), json!("Ada"));
    engine.submit_widget(thread, "name", values).unwrap();
    pins.idle().await;
    engine.dismiss_widget(thread, "name").unwrap();
}
