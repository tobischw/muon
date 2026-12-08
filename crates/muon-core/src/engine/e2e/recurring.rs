//! Recurring schedules (docs/scheduled-threads.md §9): each run starts a
//! fresh thread with the prompt, in its folder, on a new worktree from the
//! base as it is then, fetched first when asked, without touching the
//! user's checkout. Runs missed while Muon was closed start once within the
//! grace window and are recorded as missed beyond it. Off stops it; Run now
//! and Skip next leave the rest alone; deleting the schedule, or the
//! project's folder going away, stops it. An agent proposes one with
//! `schedule_thread { repeat }`, and a runner's engine fires the schedules
//! of the projects it hosts.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::chamber::{Echoes, Setup, ip};
use super::{Recorder, bundled_extensions, git, reply, tool_use, use_model};
use crate::engine::{Engine, NewThread};
use crate::protocol::{
    AgentEvent, AgentInfo, AgentOptions, AgentStatus, Effort, Envelope, PermissionMode, Project,
    Recurrence, RecurringRequest, RecurringRun, RecurringSchedule, Role, TimeOfDay, now_ms,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

const CHECK: &str = "Update the dependencies and run the tests";
const PLANNER: &str = "Every Monday at 9, pull main and check the dependencies";
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

/// Answers each run "Done.", keeping what each was sent; the planner
/// proposes a weekly schedule and keeps what it was told.
#[derive(Default)]
struct Runs {
    requests: Mutex<Vec<String>>,
    told: Mutex<Option<String>>,
}

#[async_trait]
impl Provider for Runs {
    async fn stream(
        &self,
        request: &ModelRequest,
        _: &mut (dyn FnMut(StreamEvent) + Send),
        _: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let first = request.messages[0]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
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
        if first == PLANNER {
            if steps == 0 {
                let input = json!({
                    "prompt": CHECK,
                    "title": "Dependency check",
                    "repeat": "0 9 * * 1",
                    "fetch_first": true,
                    "base": "origin/main"
                });
                let call = tool_use("s1", "schedule_thread", input);
                return Ok(reply(vec![call], StopReason::ToolUse));
            }
            *self.told.lock().unwrap() = Some(request.messages.last().unwrap().to_string());
            return Ok(say("Set up."));
        }
        if steps == 0 {
            let text = serde_json::to_string(&request.messages).unwrap();
            self.requests.lock().unwrap().push(text);
        }
        Ok(say("Done."))
    }
}

fn options() -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    }
}

fn weekly_on_mondays() -> Recurrence {
    Recurrence::Weekly {
        days: vec![1],
        at: TimeOfDay { hour: 9, minute: 0 },
    }
}

fn daily() -> Recurrence {
    Recurrence::Daily {
        at: TimeOfDay { hour: 9, minute: 0 },
    }
}

fn request(title: &str, recurrence: Recurrence) -> RecurringRequest {
    RecurringRequest {
        title: title.into(),
        prompt: CHECK.into(),
        recurrence,
        time_zone: Some("UTC".into()),
        base: None,
        fetch_first: false,
        options: options(),
        folder_id: None,
    }
}

async fn repo() -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    commit(repo.path(), "README.md", "hello\n").await;
    repo
}

async fn commit(dir: &Path, file: &str, text: &str) -> String {
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", "-A"]).await;
    git(dir, &["commit", "-qm", file]).await;
    rev(dir, "HEAD").await
}

/// What `rev` names in the repository at `dir`.
async fn rev(dir: &Path, rev: &str) -> String {
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", rev])
        .output()
        .await
        .unwrap();
    assert!(out.status.success(), "git rev-parse {rev}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn open(home: &Path, recorder: Arc<Recorder>, model: Arc<Runs>) -> Engine {
    std::fs::write(
        home.join("settings.json"),
        r#"{ "context.projectContext": false, "threads.autoTitle": false, "threads.autoGroup": false }"#,
    )
    .unwrap();
    let engine = Engine::open(home.to_path_buf(), bundled_extensions(), recorder).unwrap();
    use_model(&engine, model);
    engine
}

/// The threads started so far, in order.
fn spawned(recorder: &Recorder) -> Vec<AgentInfo> {
    recorder
        .events()
        .into_iter()
        .filter_map(|e| match e.event {
            AgentEvent::Spawned { agent } => Some(agent),
            _ => None,
        })
        .collect()
}

/// Wait for the `n`th thread to start, and for its first turn to end.
async fn nth_run(recorder: &Recorder, n: usize) -> AgentInfo {
    let info = recorder
        .wait_until("a run to start", |events| {
            let threads: Vec<&Envelope> = events
                .iter()
                .filter(|e| matches!(e.event, AgentEvent::Spawned { .. }))
                .collect();
            match threads.get(n - 1).map(|e| &e.event) {
                Some(AgentEvent::Spawned { agent }) => Some(agent.clone()),
                _ => None,
            }
        })
        .await;
    let id = info.id.clone();
    recorder
        .wait_for("the run's turn to end", |e| {
            e.agent_id == id
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    info
}

fn schedule(engine: &Engine, project: &Project, id: &str) -> RecurringSchedule {
    let schedules = engine.recurring_schedules(&project.id).unwrap();
    schedules.into_iter().find(|s| s.id == id).unwrap()
}

/// Let the scheduler look, then check nothing started.
async fn nothing_starts(recorder: &Recorder, before: usize) {
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(spawned(recorder).len(), before, "a thread started");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_weekly_schedule_starts_a_fresh_thread_from_the_main_branch_each_week() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Runs::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let folder = engine.create_folder(&project.id, "Chores", None).unwrap();
    let made = engine
        .create_recurring(
            &project.id,
            RecurringRequest {
                folder_id: Some(folder.id.clone()),
                ..request("Weekly dependency check", weekly_on_mondays())
            },
        )
        .unwrap();
    assert!(made.enabled);
    let first_due = made.next_run.expect("a next run");
    assert!(first_due > now_ms());
    assert!(spawned(&recorder).is_empty(), "nothing runs until Monday");

    // Monday 9:00 comes.
    engine.inner.schedules.skip_to(first_due);
    let first = nth_run(&recorder, 1).await;
    let day = jiff::Timestamp::from_millisecond(first_due as i64)
        .unwrap()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .strftime("%a %b %-d")
        .to_string();
    assert_eq!(first.title, format!("Weekly dependency check · {day}"));
    assert!(day.starts_with("Mon "), "{day}");
    let main_then = rev(repo.path(), "main").await;
    assert_eq!(rev(Path::new(&first.cwd), "HEAD").await, main_then);
    assert!(first.branch.as_deref().unwrap().starts_with("muon/"));
    let runs = model.requests.lock().unwrap().clone();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].contains(CHECK));
    assert!(runs[0].contains("[Recurring schedule]"), "{}", runs[0]);
    assert!(runs[0].contains("starts from `main`"));
    // It's in the folder, says where it's from, and the schedule says it ran.
    let events = recorder.events();
    let of_first = |e: &&Envelope| e.agent_id == first.id;
    assert!(events.iter().filter(of_first).any(|e| matches!(
        &e.event,
        AgentEvent::MovedToFolder { folder_id: Some(f) } if *f == folder.id
    )));
    assert!(events.iter().filter(of_first).any(|e| matches!(
        &e.event,
        AgentEvent::Scheduled { schedule } if schedule.recurring.as_ref().is_some_and(|r| r.schedule_id == made.id)
    )));
    assert!(events.iter().filter(of_first).any(|e| matches!(
        &e.event,
        AgentEvent::ScheduleFired { reason } if reason == "Every Monday at 9:00"
    )));
    let after_first = schedule(&engine, &project, &made.id);
    assert_eq!(
        after_first.last_run,
        Some(RecurringRun::Started {
            due: first_due,
            thread_id: first.id.clone()
        })
    );
    assert_eq!(after_first.next_run, Some(first_due + 7 * DAY));

    // A week later, main has moved on: the next run is a new thread from there.
    let main_now = commit(repo.path(), "CHANGELOG.md", "0.2\n").await;
    engine.inner.schedules.skip_to(first_due + 7 * DAY);
    let second = nth_run(&recorder, 2).await;
    assert_ne!(second.id, first.id);
    assert_ne!(second.cwd, first.cwd);
    assert_eq!(rev(Path::new(&second.cwd), "HEAD").await, main_now);
    assert_eq!(model.requests.lock().unwrap().len(), 2);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn fetch_first_starts_from_the_remotes_latest_without_touching_the_checkout() {
    let repo = repo().await;
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare", "-b", "main"]).await;
    let url = remote.path().to_str().unwrap();
    git(repo.path(), &["remote", "add", "origin", url]).await;
    git(repo.path(), &["push", "-q", "-u", "origin", "main"]).await;
    // Someone else pushes to the remote.
    let elsewhere = tempfile::tempdir().unwrap();
    git(elsewhere.path(), &["clone", "-q", url, "."]).await;
    git(elsewhere.path(), &["config", "user.email", "o@example.com"]).await;
    git(elsewhere.path(), &["config", "user.name", "o"]).await;
    let pushed = commit(elsewhere.path(), "upstream.txt", "new\n").await;
    git(elsewhere.path(), &["push", "-q", "origin", "main"]).await;
    // The user has local work in progress.
    std::fs::write(repo.path().join("wip.txt"), "mine\n").unwrap();
    let main_before = rev(repo.path(), "main").await;
    assert_ne!(rev(repo.path(), "origin/main").await, pushed);

    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Runs::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    // No base given: with Fetch first, the remote's main.
    let made = engine
        .create_recurring(
            &project.id,
            RecurringRequest {
                fetch_first: true,
                ..request("Morning pull", daily())
            },
        )
        .unwrap();
    engine.inner.schedules.skip_to(made.next_run.unwrap());
    let run = nth_run(&recorder, 1).await;

    assert_eq!(rev(Path::new(&run.cwd), "HEAD").await, pushed);
    assert_eq!(rev(repo.path(), "origin/main").await, pushed);
    // The checkout, its branch and its files are as they were.
    assert_eq!(rev(repo.path(), "main").await, main_before);
    assert_eq!(rev(repo.path(), "HEAD").await, main_before);
    assert!(!repo.path().join("upstream.txt").exists());
    assert_eq!(
        std::fs::read_to_string(repo.path().join("wip.txt")).unwrap(),
        "mine\n"
    );
    let told = model.requests.lock().unwrap()[0].clone();
    assert!(told.contains("starts from `origin/main`"), "{told}");
    assert!(told.contains("fetched just now"));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn runs_missed_while_closed_start_once_within_the_grace_window() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let model = Arc::new(Runs::default());
    let engine = open(home.path(), Arc::default(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let recent = engine
        .create_recurring(&project.id, request("Recent", daily()))
        .unwrap();
    let old = engine
        .create_recurring(&project.id, request("Old", daily()))
        .unwrap();
    engine.shutdown();
    drop(engine);

    // While Muon was closed: "Recent" came round three times, the last 2
    // hours ago; "Old" too, the last 13 hours ago, past the 12-hour window.
    let file = home
        .path()
        .join("projects")
        .join(&project.id)
        .join("schedules.json");
    let mut saved: Vec<Value> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let now = now_ms();
    let last_recent = now - 2 * HOUR;
    let last_old = now - 13 * HOUR;
    for s in &mut saved {
        let last = match s["title"].as_str().unwrap() {
            "Recent" => last_recent,
            _ => last_old,
        };
        s["nextRun"] = json!(last - 2 * DAY);
        // Daily, at the time of its last run.
        s["recurrence"] = json!({ "type": "everyHours", "hours": 24, "from": last - 10 * DAY });
    }
    std::fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();

    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let run = nth_run(&recorder, 1).await;
    assert!(run.title.starts_with("Recent · "), "{}", run.title);
    let fired = recorder
        .wait_for("why it started", |e| {
            e.agent_id == run.id && matches!(e.event, AgentEvent::ScheduleFired { .. })
        })
        .await;
    let AgentEvent::ScheduleFired { reason } = fired.event else {
        unreachable!()
    };
    assert!(
        reason.ends_with("while Muon was closed or asleep"),
        "{reason}"
    );
    nothing_starts(&recorder, 1).await;

    let recent = schedule(&engine, &project, &recent.id);
    assert_eq!(
        recent.last_run,
        Some(RecurringRun::Started {
            due: last_recent,
            thread_id: run.id
        })
    );
    assert_eq!(recent.next_run, Some(last_recent + DAY));
    let old = schedule(&engine, &project, &old.id);
    assert_eq!(old.last_run, Some(RecurringRun::Missed { due: last_old }));
    assert_eq!(old.next_run, Some(last_old + DAY));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_schedule_switched_off_never_runs_and_on_again_doesnt_catch_up() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), recorder.clone(), Arc::default());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let made = engine
        .create_recurring(&project.id, request("Nightly", daily()))
        .unwrap();
    let due = made.next_run.unwrap();
    engine
        .set_recurring_enabled(&project.id, &made.id, false)
        .unwrap();
    let off = schedule(&engine, &project, &made.id);
    assert!(!off.enabled);
    assert_eq!(off.next_run, None);
    engine.inner.schedules.skip_to(due + HOUR);
    nothing_starts(&recorder, 0).await;
    assert!(engine.skip_next_recurring(&project.id, &made.id).is_err());

    // On again: from now, so the run it missed while off doesn't start.
    engine
        .set_recurring_enabled(&project.id, &made.id, true)
        .unwrap();
    let on = schedule(&engine, &project, &made.id);
    assert_eq!(on.next_run, Some(due + DAY));
    nothing_starts(&recorder, 0).await;
    assert_eq!(on.last_run, None);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn run_now_starts_a_run_and_skip_next_skips_one() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Runs::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let made = engine
        .create_recurring(
            &project.id,
            request("Weekly dependency check", weekly_on_mondays()),
        )
        .unwrap();
    let monday = made.next_run.unwrap();

    let thread = engine
        .run_recurring_now(&project.id, &made.id)
        .await
        .unwrap();
    let run = nth_run(&recorder, 1).await;
    assert_eq!(run.id, thread);
    let fired = recorder
        .wait_for("why it started", |e| {
            e.agent_id == thread && matches!(e.event, AgentEvent::ScheduleFired { .. })
        })
        .await;
    assert!(
        matches!(fired.event, AgentEvent::ScheduleFired { reason } if reason == "Started by you")
    );
    let after = schedule(&engine, &project, &made.id);
    assert!(
        matches!(after.last_run, Some(RecurringRun::Started { thread_id, .. }) if thread_id == thread)
    );
    assert_eq!(after.next_run, Some(monday), "the next run stays");

    // Skip next: Monday's run doesn't start; the one a week later is next.
    engine.skip_next_recurring(&project.id, &made.id).unwrap();
    assert_eq!(
        schedule(&engine, &project, &made.id).next_run,
        Some(monday + 7 * DAY)
    );
    engine.inner.schedules.skip_to(monday + HOUR);
    nothing_starts(&recorder, 1).await;
    engine.inner.schedules.skip_to(monday + 7 * DAY);
    nth_run(&recorder, 2).await;
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_schedule_or_its_projects_folder_stops_it() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = open(home.path(), recorder.clone(), Arc::default());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let deleted = engine
        .create_recurring(&project.id, request("Deleted", daily()))
        .unwrap();
    let orphaned = engine
        .create_recurring(&project.id, request("Orphaned", daily()))
        .unwrap();

    // A run of it, then the schedule goes: its thread stays.
    let thread = engine
        .run_recurring_now(&project.id, &deleted.id)
        .await
        .unwrap();
    nth_run(&recorder, 1).await;
    engine.delete_recurring(&project.id, &deleted.id).unwrap();
    let left = engine.recurring_schedules(&project.id).unwrap();
    assert_eq!(
        left.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(),
        ["Orphaned"]
    );
    assert!(engine.inner.agent(&thread).is_ok());
    assert!(engine.delete_recurring(&project.id, &deleted.id).is_err());

    // The project's folder is deleted: the next run can't start, and it turns off.
    std::fs::remove_dir_all(repo.path()).unwrap();
    engine.inner.schedules.skip_to(orphaned.next_run.unwrap());
    let stopped = loop {
        let now = schedule(&engine, &project, &orphaned.id);
        if now.last_run.is_some() {
            break now;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(!stopped.enabled);
    assert_eq!(stopped.next_run, None);
    assert!(matches!(
        stopped.last_run,
        Some(RecurringRun::Failed { error, .. }) if error.contains("folder is gone")
    ));
    nothing_starts(&recorder, 1).await;
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_proposes_a_recurring_schedule_and_the_user_confirms_it() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let model = Arc::new(Runs::default());
    let engine = open(home.path(), recorder.clone(), model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let planner = engine
        .create_thread(NewThread::new(&project.id, PLANNER, options()))
        .await
        .unwrap();
    let proposed = recorder
        .wait_for("the proposal", |e| {
            matches!(e.event, AgentEvent::ScheduleProposed { .. })
        })
        .await;
    let AgentEvent::ScheduleProposed { proposal } = proposed.event else {
        unreachable!()
    };
    let plan = proposal.recurring.clone().expect("a recurring proposal");
    assert!(proposal.trigger.is_empty());
    assert_eq!(
        plan.recurrence,
        weekly_on_mondays(),
        "plain cron reads plainly"
    );
    assert_eq!(plan.base.as_deref(), Some("origin/main"));
    assert!(plan.fetch_first);
    assert!(engine.recurring_schedules(&project.id).unwrap().is_empty());

    engine
        .resolve_schedule_proposal(&proposal.id, Some(Default::default()))
        .await
        .unwrap();
    let resolved = recorder
        .wait_for("the answer", |e| {
            matches!(e.event, AgentEvent::ScheduleProposalResolved { .. })
        })
        .await;
    let made = engine.recurring_schedules(&project.id).unwrap();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].title, "Dependency check");
    assert_eq!(made[0].prompt, CHECK);
    assert!(made[0].fetch_first);
    assert!(matches!(
        resolved.event,
        AgentEvent::ScheduleProposalResolved { thread_id: None, recurring_id: Some(id), .. } if id == made[0].id
    ));
    recorder
        .wait_for("the planner to finish", |e| {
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
    let told = model.told.lock().unwrap().clone().unwrap();
    assert!(told.contains("Recurring schedule"), "{told}");
    assert!(told.contains("every Monday at 9:00"), "{told}");
    // Nothing ran: the first run is Monday.
    assert_eq!(spawned(&recorder).len(), 1);
    engine.shutdown();
}

/// A schedule in a project a runner hosts lives and fires there: a member
/// makes it through the host, everyone in the project hears it, and the
/// host's engine starts the run with nobody's desktop involved.
#[tokio::test]
async fn a_runners_engine_fires_the_schedules_of_the_projects_it_hosts() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let shop = &setup.shop;
    let engine = setup.host.engine();
    let mut ana = setup.join(shop, Role::Collaborator, "Ana", ip(1)).await;
    let mut vic = setup.join(shop, Role::Viewer, "Vic", ip(2)).await;
    vic.subscribe(0).await;

    let create = |title: &str| {
        json!({
            "method": "createRecurring",
            "project": shop.id,
            "request": {
                "title": title,
                "prompt": "say hi",
                "recurrence": { "type": "daily", "at": { "hour": 9, "minute": 0 } },
                "timeZone": "Europe/Berlin",
                "options": { "model": "test", "effort": "low", "mode": "fullAuto" }
            }
        })
    };
    assert_eq!(vic.refused(create("Vic's")).await, "forbidden");
    let made = ana.call(create("Morning hello")).await.unwrap();
    let id = made["id"].as_str().unwrap().to_owned();
    let ana_id = ana.welcome["you"]["member"]["id"].clone();
    assert_eq!(made["payer"], ana_id, "it runs on Ana's account");
    let heard = vic
        .wait_for("the schedule", |m| {
            m["t"] == "project" && m["event"]["type"] == "recurringSchedulesChanged"
        })
        .await;
    assert_eq!(heard["event"]["schedules"][0]["title"], "Morning hello");
    // Only Ana, or an approver, changes what runs on her account.
    let skip = json!({ "method": "skipNextRecurring", "project": shop.id, "scheduleId": id });
    assert_eq!(vic.refused(skip).await, "forbidden");
    // A schedule waiting isn't work: it keeps no one's computer awake.
    assert!(!engine.shared_agents_running());

    // 9:00 in Berlin comes, with no desktop open: the host starts the run.
    let due = engine.recurring_schedules(&shop.id).unwrap()[0]
        .next_run
        .unwrap();
    engine.inner.schedules.skip_to(due);
    let spawned = vic
        .wait_for("the run", |m| {
            m["t"] == "event" && m["envelope"]["event"]["type"] == "spawned"
        })
        .await;
    let thread = spawned["envelope"]["agentId"].as_str().unwrap().to_owned();
    assert!(
        spawned["envelope"]["event"]["agent"]["title"]
            .as_str()
            .unwrap()
            .starts_with("Morning hello · ")
    );
    setup.wait_idle(&thread).await;
    let ran = &engine.recurring_schedules(&shop.id).unwrap()[0];
    assert!(
        matches!(&ran.last_run, Some(RecurringRun::Started { thread_id, .. }) if *thread_id == thread)
    );
}
