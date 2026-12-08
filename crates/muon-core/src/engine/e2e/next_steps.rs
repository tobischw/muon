//! Next steps after a turn: a scripted cheap model's suggestions are
//! recorded as a display-only event that survives a restart and never
//! reaches the agent's history; the setting turns the call off; subagents
//! and failed turns get none.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, reply, tool_use, use_model_with_titles};
use crate::engine::next_steps::SYSTEM;
use crate::engine::{Engine, NewMessage, NewThread};
use crate::protocol::{
    AgentEvent, AgentKind, AgentOptions, AgentStatus, Effort, Envelope, MessageMode, PermissionMode,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const STEPS: &str = "- Add tests for the parser\n- Deploy to staging";

/// Answers next-steps calls with [`STEPS`]. Agents: a message with
/// "delegate" starts a subagent first, one with "fail" fails, the rest get
/// a short reply. Records every request.
#[derive(Default)]
struct StepsModel {
    step_prompts: Mutex<Vec<String>>,
    /// Each agent request's system prompt and messages.
    agent_requests: Mutex<Vec<Value>>,
}

impl StepsModel {
    fn step_prompts(&self) -> Vec<String> {
        self.step_prompts.lock().unwrap().clone()
    }

    fn agent_requests(&self) -> Vec<Value> {
        self.agent_requests.lock().unwrap().clone()
    }
}

#[async_trait]
impl Provider for StepsModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if request.system == SYSTEM {
            assert!(request.tools.is_empty() && request.max_tokens.is_some());
            let prompt = request.messages[0]["content"][0]["text"].as_str().unwrap();
            self.step_prompts.lock().unwrap().push(prompt.to_owned());
            return Ok(reply(
                vec![json!({"type": "text", "text": STEPS})],
                StopReason::EndTurn,
            ));
        }
        self.agent_requests
            .lock()
            .unwrap()
            .push(json!({"system": request.system, "messages": request.messages}));
        let text = |t: &str| {
            Ok(reply(
                vec![json!({"type": "text", "text": t})],
                StopReason::EndTurn,
            ))
        };
        if request.system.starts_with("You are a Muon subagent") {
            return text("Mapped the API.");
        }
        let last = request.messages.last().unwrap()["content"].to_string();
        if last.contains("tool_result") {
            return text("The parser handles nested lists now.");
        }
        if last.contains("fail") {
            return Err(ProviderError::Api("API error 400: invalid request".into()));
        }
        if last.contains("delegate") {
            let task = json!({"description": "Map the API", "prompt": "map the api"});
            return Ok(reply(
                vec![tool_use("t1", "task", task)],
                StopReason::ToolUse,
            ));
        }
        text("The parser handles nested lists now.")
    }
}

/// An engine on a plain folder holding a Cargo project, answered by `model`.
/// Bind every field: the folders are deleted when dropped.
struct Setup {
    engine: Engine,
    recorder: Arc<Recorder>,
    project: String,
    home: tempfile::TempDir,
    repo: tempfile::TempDir,
}

async fn setup(model: Arc<StepsModel>, suggest: bool) -> Setup {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("Cargo.toml"), "[package]\nname = \"p\"\n").unwrap();
    let settings = json!({
        "threads.useWorktrees": false,
        "context.projectContext": false,
        "threads.autoTitle": false,
        "threads.autoGroup": false,
        "threads.suggestNextSteps": suggest,
    });
    std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model_with_titles(&engine, model);
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    Setup {
        engine,
        recorder,
        project: project.id,
        home,
        repo,
    }
}

async fn start(engine: &Engine, project: &str, text: &str) -> String {
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    engine
        .create_thread(NewThread::new(project, text, options))
        .await
        .unwrap()
}

/// The thread's suggestions for `turn`, once they're in.
async fn suggested(recorder: &Recorder, thread: &str, turn: u32) -> (Vec<String>, Option<String>) {
    let found = recorder
        .wait_for("next steps", |e| {
            e.agent_id == thread && is_steps_for(e, turn)
        })
        .await;
    let AgentEvent::NextStepsSuggested {
        prompts,
        test_command,
        ..
    } = found.event
    else {
        unreachable!()
    };
    (prompts, test_command)
}

fn is_steps_for(e: &Envelope, turn: u32) -> bool {
    matches!(&e.event, AgentEvent::NextStepsSuggested { turn: t, .. } if *t == turn)
}

fn steps_events(events: &[Envelope]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e.event, AgentEvent::NextStepsSuggested { .. }))
        .count()
}

/// Runs "Fix the parser" and a second message, and returns the agent's requests with the
/// folders' paths taken out, so two runs compare.
async fn two_turns(suggest: bool) -> (Setup, Arc<StepsModel>, String, Vec<Value>) {
    let model = Arc::new(StepsModel::default());
    let setup = setup(model.clone(), suggest).await;
    let thread = start(&setup.engine, &setup.project, "Fix the parser").await;
    // Turn 1's test command arrives with or without suggestions, so it marks the end of its work.
    suggested(&setup.recorder, &thread, 1).await;
    let next = NewMessage::new("And the export button", MessageMode::Queue);
    setup.engine.send_message(&thread, next).unwrap();
    suggested(&setup.recorder, &thread, 2).await;
    let paths = [setup.repo.path(), setup.home.path()].map(|p| p.to_str().unwrap().to_owned());
    let requests = model
        .agent_requests()
        .iter()
        .map(|r| {
            let text = paths
                .iter()
                .fold(r.to_string(), |text, path| text.replace(path, "<dir>"));
            serde_json::from_str(&text).unwrap()
        })
        .collect();
    (setup, model, thread, requests)
}

#[tokio::test(flavor = "multi_thread")]
async fn suggestions_are_recorded_and_never_reach_the_model() {
    let (on, model, thread, requests) = two_turns(true).await;
    let (prompts, test_command) = suggested(&on.recorder, &thread, 1).await;
    assert_eq!(prompts, ["Add tests for the parser", "Deploy to staging"]);
    assert_eq!(test_command.as_deref(), Some("cargo test"));
    // One call per turn, with the user's message and the reply.
    let asked = model.step_prompts();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].contains("Fix the parser") && asked[0].contains("nested lists now"));
    assert!(asked[1].contains("And the export button"));

    // The agent's requests are exactly those of a run without suggestions.
    let (_off, _, _, without) = two_turns(false).await;
    assert_eq!(requests.len(), 2);
    assert_eq!(requests, without);
    assert!(!requests[1].to_string().contains("Deploy to staging"));

    // Recorded, so a restart shows them; still out of the history.
    on.engine.shutdown();
    let reopened = Engine::open(
        on.home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    assert_eq!(steps_events(&reopened.snapshot()), 2);
    let history = reopened
        .inner
        .agent(&thread)
        .unwrap()
        .conversation
        .lock()
        .await
        .messages
        .clone();
    assert!(!json!(history).to_string().contains("Deploy to staging"));
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_the_setting_off_makes_no_call() {
    let (off, model, thread, _) = two_turns(false).await;
    let events = off.recorder.events();
    for turn in [1, 2] {
        let steps = events
            .iter()
            .find(|e| e.agent_id == thread && is_steps_for(e, turn));
        let Some(AgentEvent::NextStepsSuggested {
            prompts,
            test_command,
            ..
        }) = steps.map(|e| &e.event)
        else {
            panic!("no next steps for turn {turn}")
        };
        assert!(prompts.is_empty(), "app actions only");
        assert_eq!(test_command.as_deref(), Some("cargo test"));
    }
    assert!(model.step_prompts().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn subagents_and_failed_turns_get_no_suggestions() {
    let model = Arc::new(StepsModel::default());
    let Setup {
        engine,
        recorder,
        project,
        home: _home,
        repo: _repo,
    } = setup(model.clone(), true).await;
    let thread = start(&engine, &project, "Please delegate the mapping").await;
    suggested(&recorder, &thread, 1).await;
    let events = recorder.events();
    let subagent = events
        .iter()
        .find_map(|e| match &e.event {
            AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent => {
                Some(agent.id.clone())
            }
            _ => None,
        })
        .expect("a subagent ran");
    assert!(
        !events
            .iter()
            .any(|e| e.agent_id == subagent && is_steps_for(e, 1))
    );
    assert_eq!(model.step_prompts().len(), 1, "the thread's turn only");

    let next = NewMessage::new("Now fail please", MessageMode::Queue);
    engine.send_message(&thread, next).unwrap();
    recorder
        .wait_for("failed turn", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Failed,
                        ..
                    }
                )
        })
        .await;
    // Anything spawned at the turn's end would have answered by now.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(model.step_prompts().len(), 1);
    assert_eq!(steps_events(&recorder.events()), 1);
}
