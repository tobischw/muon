//! What an agent hears about its resources, and how it reports problems in
//! a run nobody watches: a long turn is told how long it has run, once per
//! milestone, appended after its tool results so earlier requests stay
//! byte-for-byte the prefix of later ones; a scheduled run gets
//! `report_problem` (a plain thread doesn't), and its report is recorded,
//! and still there after a restart.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, is_idle, reply, tool_use, use_model};
use crate::engine::{Engine, Inner, NewThread, problems};
use crate::protocol::{
    AgentEvent, AgentOptions, Effort, PermissionMode, ProblemKind, ProblemReport,
    ScheduleCondition, ScheduleRequest, now_ms,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const LONG: &str = "Work on this for a while";
const SCHEDULED: &str = "Deploy to staging";
const ELAPSED_NOTE: &str = "[Muon] This turn started 30 minutes ago.";

/// One request as the model got it.
struct Seen {
    messages: Vec<Value>,
    tools: Vec<String>,
}

/// Plays each thread by its first message. The long one's clock is moved
/// back half an hour at its first step, then it reads twice; the scheduled
/// one reports a missing credential and stops.
#[derive(Default)]
struct Runs {
    inner: OnceLock<Arc<Inner>>,
    seen: Mutex<Vec<(String, Seen)>>,
}

impl Runs {
    /// The requests of the thread that started with `first`.
    fn of(&self, first: &str) -> Vec<Seen> {
        let seen = self.seen.lock().unwrap();
        seen.iter()
            .filter(|(f, _)| f == first)
            .map(|(_, s)| Seen {
                messages: s.messages.clone(),
                tools: s.tools.clone(),
            })
            .collect()
    }
}

#[async_trait]
impl Provider for Runs {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let first = request.messages[0]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let step = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        let tools = request
            .tools
            .iter()
            .map(|t| t["name"].as_str().unwrap_or_default().to_owned())
            .collect();
        let seen = Seen {
            messages: request.messages.clone(),
            tools,
        };
        self.seen.lock().unwrap().push((first.clone(), seen));
        let call = |id: &str, name: &str, input: Value| {
            reply(vec![tool_use(id, name, input)], StopReason::ToolUse)
        };
        let say = |text: &str| {
            reply(
                vec![json!({"type": "text", "text": text})],
                StopReason::EndTurn,
            )
        };
        Ok(match (first.as_str(), step) {
            (LONG, 0) => {
                let id = request.cache_key.as_deref().unwrap();
                let agent = self.inner.get().unwrap().agent(id).unwrap();
                let half_an_hour = Duration::from_secs(31 * 60);
                agent.clock.lock().unwrap().pretend_started(half_an_hour);
                call("r1", "read_file", json!({"path": "README.md"}))
            }
            (LONG, 1) => call("r2", "read_file", json!({"path": "README.md"})),
            (SCHEDULED, 0) => call(
                "p1",
                problems::TOOL_NAME,
                json!({
                    "summary": "The staging deploy key is rejected",
                    "details": "deploy.sh exited with 401 Unauthorized.",
                    "kind": "environment",
                }),
            ),
            _ => say("Done."),
        })
    }
}

async fn repo() -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;
    repo
}

fn open(home: &std::path::Path, recorder: Arc<Recorder>, model: Arc<Runs>) -> Engine {
    std::fs::write(
        home.join("settings.json"),
        r#"{ "context.projectContext": false, "threads.autoTitle": false }"#,
    )
    .unwrap();
    let engine = Engine::open(home.to_path_buf(), bundled_extensions(), recorder).unwrap();
    model.inner.get_or_init(|| engine.inner.clone());
    use_model(&engine, model);
    engine
}

fn options() -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    }
}

fn mentions(messages: &[Value], text: &str) -> usize {
    serde_json::to_string(messages)
        .unwrap()
        .matches(text)
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_turn_hears_how_long_it_has_run_once_after_its_results() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Runs::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let thread = engine
        .create_thread(NewThread::new(&project.id, LONG, options()))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;

    let requests = model.of(LONG);
    assert_eq!(requests.len(), 3);
    let [first, second, third] = &requests[..] else {
        unreachable!()
    };
    assert_eq!(mentions(&first.messages, ELAPSED_NOTE), 0);
    // After the first step's results, in the message that wasn't sent yet.
    let last = second.messages.last().unwrap();
    assert_eq!(last["content"][0]["type"], "tool_result");
    assert!(
        last["content"][1]["text"]
            .as_str()
            .unwrap()
            .starts_with(ELAPSED_NOTE)
    );
    // Told once, and nothing sent before changes.
    assert_eq!(mentions(&third.messages, ELAPSED_NOTE), 1);
    assert_eq!(second.messages[..first.messages.len()], first.messages[..]);
    assert_eq!(third.messages[..second.messages.len()], second.messages[..]);
    // A thread the user started doesn't report problems; it tells them.
    assert!(!first.tools.iter().any(|t| t == problems::TOOL_NAME));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_run_reports_a_problem_that_outlives_a_restart() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Runs::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let request = ScheduleRequest {
        prompt: SCHEDULED.into(),
        trigger: vec![ScheduleCondition::At {
            time: now_ms() + 100,
        }],
        title: None,
        options: options(),
    };
    let run = engine.schedule_thread(&project.id, request).await.unwrap();
    let expected = ProblemReport {
        summary: "The staging deploy key is rejected".into(),
        details: Some("deploy.sh exited with 401 Unauthorized.".into()),
        kind: Some(ProblemKind::Environment),
    };
    let reported = recorder
        .wait_for("the problem report", |e| {
            e.agent_id == run && matches!(e.event, AgentEvent::ProblemReported { .. })
        })
        .await;
    assert!(
        matches!(&reported.event, AgentEvent::ProblemReported { report } if *report == expected)
    );
    recorder.wait_for("run idle", |e| is_idle(e, &run)).await;

    let requests = model.of(SCHEDULED);
    let first = &requests[0];
    assert!(first.tools.iter().any(|t| t == problems::TOOL_NAME));
    // The run's note says nobody is watching and what the tool is for.
    assert_eq!(
        mentions(&first.messages, "report it with `report_problem`"),
        1
    );
    // The agent heard it went through, and finished its turn.
    let result = &requests[1].messages.last().unwrap()["content"][0];
    assert_eq!(result["content"], "Reported. The user will see it.");
    engine.shutdown();
    drop(engine);

    let reopened = open(home.path(), Arc::new(Recorder::default()), model.clone());
    assert!(reopened.snapshot().iter().any(|e| e.agent_id == run
        && matches!(&e.event, AgentEvent::ProblemReported { report } if *report == expected)));
    reopened.shutdown();
}
