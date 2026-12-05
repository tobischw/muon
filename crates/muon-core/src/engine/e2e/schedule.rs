//! Scheduled threads: an agent schedules one after another thread and it
//! starts, with that thread's report, once the other finishes; a failed
//! dependency blocks it; a schedule outlives a restart. Reminders: an agent
//! sets one for a time or after a thread, and it notifies without a model
//! call; it outlives a restart and can be cancelled.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, reply, tool_use, use_model};
use crate::engine::{Engine, NewThread};
use crate::protocol::{
    AgentEvent, AgentOptions, AgentStatus, Effort, PermissionMode, ScheduleCondition, ScheduleEdit,
    ScheduleRequest, WaitFor, now_ms,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const REFACTOR: &str = "Refactor the UI";
const PLANNER: &str = "After the UI refactor finishes, run a linter audit";
const AUDIT: &str = "Run a linter audit";
const BROKEN: &str = "Break on purpose";
const SAY_HI: &str = "In 10 minutes send me a notification to say hi";
const STRETCH: &str = "Remind me to stretch in a moment";
const WHEN_DONE: &str = "Notify me when the UI refactor is done";

/// Plays each thread by its first message. The refactor works until
/// `release`; the planner lists threads and schedules the audit after the
/// refactor; the audit's requests are kept.
#[derive(Default)]
struct Threads {
    refactor_id: Mutex<Option<String>>,
    release: AtomicBool,
    waiting_for_release: AtomicBool,
    listed: Mutex<Option<String>>,
    audit_requests: Mutex<Vec<String>>,
    /// Requests from the threads that set reminders, with the first one's tools and system prompt.
    reminder_requests: AtomicUsize,
    first_reminder_request: Mutex<Option<(String, Vec<String>)>>,
}

#[async_trait]
impl Provider for Threads {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        cancel: &CancellationToken,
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
        let say = |text: &str| {
            reply(
                vec![json!({"type": "text", "text": text})],
                StopReason::EndTurn,
            )
        };
        if [SAY_HI, STRETCH, WHEN_DONE].contains(&first.as_str()) {
            self.reminder_requests.fetch_add(1, Ordering::SeqCst);
            let tools = request
                .tools
                .iter()
                .map(|t| t["name"].to_string())
                .collect();
            let mut seen = self.first_reminder_request.lock().unwrap();
            seen.get_or_insert((request.system.clone(), tools));
        }
        let remind = |input: serde_json::Value| {
            reply(
                vec![tool_use("r1", "schedule_reminder", input)],
                StopReason::ToolUse,
            )
        };
        match (first.as_str(), step) {
            (SAY_HI, 0) => Ok(remind(json!({"message": "Hi", "in_minutes": 10}))),
            (STRETCH, 0) => Ok(remind(json!({"message": "Stretch", "in_minutes": 0.025}))),
            (WHEN_DONE, 0) => {
                let refactor = self.refactor_id.lock().unwrap().clone().unwrap();
                Ok(remind(
                    json!({"message": "The refactor is done", "after_threads": [refactor]}),
                ))
            }
            (SAY_HI | STRETCH | WHEN_DONE, _) => Ok(say("Reminder set.")),
            (REFACTOR, 0) => Ok(reply(
                vec![tool_use(
                    "w1",
                    "write_file",
                    json!({"path": "ui.txt", "content": "refactored\n"}),
                )],
                StopReason::ToolUse,
            )),
            (REFACTOR, _) => {
                self.waiting_for_release.store(true, Ordering::SeqCst);
                while !self.release.load(Ordering::SeqCst) {
                    if cancel.is_cancelled() {
                        return Err(ProviderError::Cancelled);
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Ok(say("Refactor done: the sidebar is split into panels."))
            }
            (PLANNER, 0) => Ok(reply(
                vec![tool_use("l1", "list_threads", json!({}))],
                StopReason::ToolUse,
            )),
            (PLANNER, 1) => {
                *self.listed.lock().unwrap() = Some(request.messages.last().unwrap().to_string());
                let refactor = self.refactor_id.lock().unwrap().clone().unwrap();
                Ok(reply(
                    vec![tool_use(
                        "s1",
                        "schedule_thread",
                        json!({"prompt": AUDIT, "title": "Linter audit", "after_threads": [refactor]}),
                    )],
                    StopReason::ToolUse,
                ))
            }
            (PLANNER, _) => Ok(say("Scheduled the audit.")),
            (AUDIT, _) => {
                let text = serde_json::to_string(&request.messages).unwrap();
                self.audit_requests.lock().unwrap().push(text);
                Ok(say("Audit clean."))
            }
            (BROKEN, _) => Err(ProviderError::Api("The model is down".into())),
            _ => Ok(say("ok")),
        }
    }
}

fn options() -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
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

fn open(home: &std::path::Path, recorder: Arc<Recorder>, model: Arc<Threads>) -> Engine {
    std::fs::write(
        home.join("settings.json"),
        r#"{ "context.projectContext": false, "threads.autoTitle": false }"#,
    )
    .unwrap();
    let engine = Engine::open(home.to_path_buf(), bundled_extensions(), recorder).unwrap();
    use_model(&engine, model);
    engine
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_schedules_a_thread_that_starts_with_the_report_it_waited_for() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Threads::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();

    let refactor = engine
        .create_thread(NewThread::new(&project.id, REFACTOR, options()))
        .await
        .unwrap();
    *model.refactor_id.lock().unwrap() = Some(refactor.clone());
    until("the refactor to be at work", || {
        model.waiting_for_release.load(Ordering::SeqCst)
    })
    .await;

    let planner = engine
        .create_thread(NewThread::new(&project.id, PLANNER, options()))
        .await
        .unwrap();
    let proposed = recorder
        .wait_for("a proposal", |e| {
            matches!(e.event, AgentEvent::ScheduleProposed { .. })
        })
        .await;
    assert_eq!(proposed.agent_id, planner);
    let AgentEvent::ScheduleProposed { proposal } = proposed.event else {
        unreachable!()
    };
    assert_eq!(proposal.title, "Linter audit");
    assert_eq!(
        proposal.trigger,
        vec![ScheduleCondition::AfterThreads {
            thread_ids: vec![refactor.clone()],
            when: WaitFor::AllDone,
        }]
    );
    // It plans to build on the refactor's branch, and the card says so.
    assert_eq!(proposal.base.thread_id.as_deref(), Some(refactor.as_str()));
    let listed = model.listed.lock().unwrap().clone().unwrap();
    assert!(
        listed.contains(&format!("{refactor} “{REFACTOR}” · running")),
        "{listed}"
    );

    let audit = engine
        .resolve_schedule_proposal(&proposal.id, Some(ScheduleEdit::default()))
        .await
        .unwrap()
        .expect("a thread");
    recorder
        .wait_for("the planner to hear it was confirmed", |e| {
            e.agent_id == planner
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    assert!(recorder.events().iter().any(|e| e.agent_id == audit
        && matches!(&e.event, AgentEvent::Scheduled { schedule } if schedule.prompt == AUDIT)));
    // Nothing runs, and no model is called, while it waits.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(model.audit_requests.lock().unwrap().is_empty());

    model.release.store(true, Ordering::SeqCst);
    let fired = recorder
        .wait_for("the audit to start", |e| {
            e.agent_id == audit && matches!(e.event, AgentEvent::ScheduleFired { .. })
        })
        .await;
    let AgentEvent::ScheduleFired { reason } = fired.event else {
        unreachable!()
    };
    assert_eq!(reason, format!("{REFACTOR} finished"));
    until("the audit's first request", || {
        !model.audit_requests.lock().unwrap().is_empty()
    })
    .await;
    let request = model.audit_requests.lock().unwrap()[0].clone();
    assert!(request.contains("[Scheduled thread]"), "{request}");
    assert!(request.contains("Refactor done: the sidebar is split into panels."));

    // Its worktree starts from the refactor's (unmerged) branch.
    let info = engine.inner.agent(&audit).unwrap().info.clone();
    assert!(std::path::Path::new(&info.cwd).join("ui.txt").exists());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_dependency_blocks_until_the_user_runs_it_anyway() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Threads::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let broken = engine
        .create_thread(NewThread::new(&project.id, BROKEN, options()))
        .await
        .unwrap();
    let request = ScheduleRequest {
        prompt: AUDIT.into(),
        trigger: vec![ScheduleCondition::AfterThreads {
            thread_ids: vec![broken.clone()],
            when: WaitFor::AllDone,
        }],
        title: Some("Linter audit".into()),
        options: options(),
    };
    let audit = engine.schedule_thread(&project.id, request).await.unwrap();

    let blocked = recorder
        .wait_for("the schedule to block", |e| {
            e.agent_id == audit && matches!(e.event, AgentEvent::ScheduleBlocked { .. })
        })
        .await;
    let AgentEvent::ScheduleBlocked { reason } = blocked.event else {
        unreachable!()
    };
    assert_eq!(reason, format!("“{BROKEN}” failed"));
    assert!(model.audit_requests.lock().unwrap().is_empty());

    engine.run_now(&audit).await.unwrap();
    recorder
        .wait_for("it to start", |e| {
            e.agent_id == audit
                && matches!(&e.event, AgentEvent::ScheduleFired { reason } if reason == "Started by you")
        })
        .await;
    until("the audit's request", || {
        !model.audit_requests.lock().unwrap().is_empty()
    })
    .await;
    assert!(engine.run_now(&audit).await.is_err(), "it already started");
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_schedule_due_while_muon_was_closed_fires_on_launch() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let model = Arc::new(Threads::default());
    let engine = open(home.path(), Arc::new(Recorder::default()), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let at = now_ms() + 1_500;
    let request = ScheduleRequest {
        prompt: AUDIT.into(),
        trigger: vec![ScheduleCondition::At { time: at }],
        title: None,
        options: options(),
    };
    let audit = engine.schedule_thread(&project.id, request).await.unwrap();
    engine.shutdown();
    drop(engine);

    tokio::time::sleep(Duration::from_millis(1_800)).await;
    assert!(model.audit_requests.lock().unwrap().is_empty(), "closed");
    let recorder = Arc::new(Recorder::default());
    let reopened = open(home.path(), recorder.clone(), model.clone());
    // The schedule came back with the thread, from its record and events.
    assert!(reopened.snapshot().iter().any(|e| e.agent_id == audit
        && matches!(&e.event, AgentEvent::Scheduled { schedule } if schedule.trigger == vec![ScheduleCondition::At { time: at }])));
    recorder
        .wait_for("it to fire on launch", |e| {
            e.agent_id == audit && matches!(e.event, AgentEvent::ScheduleFired { .. })
        })
        .await;
    until("the audit's request", || {
        !model.audit_requests.lock().unwrap().is_empty()
    })
    .await;
    reopened.shutdown();
}

/// The reminder a thread's agent set, once it's set and the agent's turn ended.
async fn reminder_set(recorder: &Recorder, thread: &str) -> crate::protocol::Reminder {
    let set = recorder
        .wait_for("the reminder", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::ReminderSet { .. })
        })
        .await;
    recorder
        .wait_for("the agent's turn to end", |e| {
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
    let AgentEvent::ReminderSet { reminder } = set.event else {
        unreachable!()
    };
    reminder
}

fn reminder_fired(recorder: &Recorder) -> Option<(String, String)> {
    recorder.events().into_iter().find_map(|e| match e.event {
        AgentEvent::ReminderFired {
            message, reason, ..
        } => Some((message, reason)),
        _ => None,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn in_ten_minutes_notify_me_sets_a_reminder_that_fires_without_a_model_call() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Threads::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let thread = engine
        .create_thread(NewThread::new(&project.id, SAY_HI, options()))
        .await
        .unwrap();
    let reminder = reminder_set(&recorder, &thread).await;

    // The agent was offered the tool and told not to use shell timers.
    let (system, tools) = model
        .first_reminder_request
        .lock()
        .unwrap()
        .clone()
        .unwrap();
    assert!(
        tools.contains(&"\"schedule_reminder\"".to_owned()),
        "{tools:?}"
    );
    assert!(system.contains("Never wait or schedule with `sleep`"));
    // "In 10 minutes" became a time ten minutes from now.
    assert_eq!(reminder.message, "Hi");
    let [ScheduleCondition::At { time }] = reminder.trigger.as_slice() else {
        panic!("{:?}", reminder.trigger)
    };
    let in_ten = now_ms() + 600_000;
    assert!(time.abs_diff(in_ten) < 5_000, "{time} vs {in_ten}");
    // Its tool row says so, without a confirmation card.
    assert!(recorder.events().iter().any(|e| matches!(&e.event,
        AgentEvent::ToolFinished { result, .. } if result.summary.starts_with("at "))));
    assert!(
        !recorder
            .events()
            .iter()
            .any(|e| matches!(e.event, AgentEvent::ScheduleProposed { .. }))
    );

    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(reminder_fired(&recorder), None, "not yet");
    let requests = model.reminder_requests.load(Ordering::SeqCst);

    engine.inner.schedules.skip(Duration::from_secs(601));
    let fired = recorder
        .wait_for("the reminder to go off", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::ReminderFired { .. })
        })
        .await;
    let AgentEvent::ReminderFired {
        reminder_id,
        message,
        reason,
    } = fired.event
    else {
        unreachable!()
    };
    assert_eq!((reminder_id, message.as_str()), (reminder.id, "Hi"));
    assert!(reason.starts_with("It's "), "{reason}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(model.reminder_requests.load(Ordering::SeqCst), requests);
    let agent = engine.inner.agent(&thread).unwrap();
    assert!(agent.conversation.lock().await.reminders.is_empty());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reminder_due_while_muon_was_closed_fires_on_launch() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Threads::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let thread = engine
        .create_thread(NewThread::new(&project.id, STRETCH, options()))
        .await
        .unwrap();
    let reminder = reminder_set(&recorder, &thread).await;
    engine.shutdown();
    drop(engine);

    tokio::time::sleep(Duration::from_millis(1_800)).await;
    assert_eq!(reminder_fired(&recorder), None, "closed");
    let requests = model.reminder_requests.load(Ordering::SeqCst);
    let recorder = Arc::new(Recorder::default());
    let reopened = open(home.path(), recorder.clone(), model.clone());
    // It came back with its thread's events.
    assert!(reopened.snapshot().iter().any(|e| e.agent_id == thread
        && matches!(&e.event, AgentEvent::ReminderSet { reminder: r } if *r == reminder)));
    recorder
        .wait_for("it to go off on launch", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::ReminderFired { .. })
        })
        .await;
    assert_eq!(model.reminder_requests.load(Ordering::SeqCst), requests);
    reopened.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_reminder_never_fires() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Threads::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let thread = engine
        .create_thread(NewThread::new(&project.id, SAY_HI, options()))
        .await
        .unwrap();
    let reminder = reminder_set(&recorder, &thread).await;

    engine.cancel_reminder(&thread, &reminder.id).await.unwrap();
    assert!(recorder.events().iter().any(|e| matches!(&e.event,
        AgentEvent::ReminderCancelled { reminder_id } if *reminder_id == reminder.id)));
    assert!(engine.cancel_reminder(&thread, &reminder.id).await.is_err());
    engine.inner.schedules.skip(Duration::from_secs(601));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(reminder_fired(&recorder), None);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reminder_after_another_thread_fires_when_it_finishes() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Threads::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let refactor = engine
        .create_thread(NewThread::new(&project.id, REFACTOR, options()))
        .await
        .unwrap();
    *model.refactor_id.lock().unwrap() = Some(refactor.clone());
    until("the refactor to be at work", || {
        model.waiting_for_release.load(Ordering::SeqCst)
    })
    .await;
    let thread = engine
        .create_thread(NewThread::new(&project.id, WHEN_DONE, options()))
        .await
        .unwrap();
    let reminder = reminder_set(&recorder, &thread).await;
    assert_eq!(
        reminder.trigger,
        vec![ScheduleCondition::AfterThreads {
            thread_ids: vec![refactor.clone()],
            when: WaitFor::AllDone,
        }]
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(reminder_fired(&recorder), None, "the refactor still runs");
    let requests = model.reminder_requests.load(Ordering::SeqCst);

    model.release.store(true, Ordering::SeqCst);
    recorder
        .wait_for("the reminder to go off", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::ReminderFired { .. })
        })
        .await;
    assert_eq!(
        reminder_fired(&recorder),
        Some((
            "The refactor is done".to_owned(),
            format!("{REFACTOR} finished")
        ))
    );
    assert_eq!(model.reminder_requests.load(Ordering::SeqCst), requests);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reminder_missed_by_over_an_hour_waits_for_the_user() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Threads::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let thread = engine
        .create_thread(NewThread::new(&project.id, SAY_HI, options()))
        .await
        .unwrap();
    let reminder = reminder_set(&recorder, &thread).await;

    // Asleep for two hours: it's blocked, and stays so on later looks.
    engine.inner.schedules.skip(Duration::from_secs(2 * 3600));
    recorder
        .wait_for("the reminder to block", |e| {
            matches!(&e.event, AgentEvent::ReminderSet { reminder: r }
                if r.id == reminder.id && r.blocked_reason.as_deref().is_some_and(|b| b.contains("passed while Muon was closed")))
        })
        .await;
    engine.inner.schedules.skip(Duration::from_secs(60));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(reminder_fired(&recorder), None);
    engine.cancel_reminder(&thread, &reminder.id).await.unwrap();
    engine.shutdown();
}
