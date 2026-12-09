//! Where a turn's time goes outside the model: a scripted model answers at
//! once, so every gap between its requests is the engine's own work (tools,
//! hooks, git, saving). Ignored in the normal run; time it with
//! `cargo test --release -p muon-core turn_timing -- --ignored --nocapture`.

use std::collections::VecDeque;
use std::path::Path;
use std::time::Instant;

use super::*;
use crate::protocol::MessageMode;

/// Envelopes with when they arrived.
#[derive(Default)]
struct Clocked(Mutex<Vec<(Instant, Envelope)>>);

impl EventSink for Clocked {
    fn emit(&self, envelope: &Envelope) {
        self.0
            .lock()
            .unwrap()
            .push((Instant::now(), envelope.clone()));
    }
}

impl Clocked {
    /// When the first event matching `predicate` arrived, once one has.
    async fn when(&self, what: &str, predicate: impl Fn(&Envelope) -> bool) -> Instant {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let found = self
                .0
                .lock()
                .unwrap()
                .iter()
                .find(|(_, e)| predicate(e))
                .map(|(at, _)| *at);
            if let Some(at) = found {
                return at;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }
}

/// One thread request: when it reached the model, and when the answer left.
#[derive(Clone, Copy)]
struct Call {
    arrived: Instant,
    answered: Instant,
}

/// Answers the thread's requests from a script, in order; subagents report at once.
struct ClockedModel {
    script: Mutex<VecDeque<ModelResponse>>,
    calls: Mutex<Vec<Call>>,
    subagent_first: Mutex<Option<Instant>>,
}

#[async_trait]
impl Provider for ClockedModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let arrived = Instant::now();
        if request.system.starts_with("You are a Muon subagent") {
            self.subagent_first.lock().unwrap().get_or_insert(arrived);
            return Ok(say("Report"));
        }
        let response = self
            .script
            .lock()
            .unwrap()
            .pop_front()
            .expect("a scripted reply");
        let answered = Instant::now();
        self.calls.lock().unwrap().push(Call { arrived, answered });
        Ok(response)
    }
}

/// A step of parallel reads, two writes, two shell commands and a subagent,
/// then the answer; then a queued second turn, and a third sent once idle.
/// The second write and command show a guard hook's cost once it's running.
fn script() -> VecDeque<ModelResponse> {
    let reads = vec![
        tool_use("r1", "read_file", json!({"path": "README.md"})),
        tool_use("r2", "glob", json!({"pattern": "**/*.rs"})),
        tool_use("r3", "grep", json!({"pattern": "fn lib"})),
        tool_use("r4", "read_file", json!({"path": "src/lib.rs"})),
    ];
    VecDeque::from([
        reply(reads, StopReason::ToolUse),
        calling(
            "w1",
            "write_file",
            json!({"path": "notes.md", "content": "notes\n"}),
        ),
        calling(
            "w2",
            "write_file",
            json!({"path": "more.md", "content": "more\n"}),
        ),
        calling(
            "b1",
            "bash",
            json!({"command": "ls", "description": "List files"}),
        ),
        calling(
            "b2",
            "bash",
            json!({"command": "ls src", "description": "List sources"}),
        ),
        calling(
            "s1",
            "task",
            json!({"description": "Look", "prompt": "look"}),
        ),
        say("Done."),
        say("Second."),
        say("Third."),
    ])
}

/// A committed repository with a few source files and `bulk` more.
async fn repository(bulk: usize) -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    let p = repo.path();
    git(p, &["init", "-q", "-b", "main"]).await;
    git(p, &["config", "user.email", "t@example.com"]).await;
    git(p, &["config", "user.name", "t"]).await;
    std::fs::create_dir_all(p.join("src")).unwrap();
    std::fs::write(p.join("README.md"), "hello\n").unwrap();
    std::fs::write(p.join("src/lib.rs"), "pub fn lib() {}\n").unwrap();
    for i in 0..bulk {
        let dir = p.join(format!("data/d{}", i / 100));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("f{i}.txt")),
            format!("line {i}\n").repeat(400),
        )
        .unwrap();
    }
    git(p, &["add", "-A"]).await;
    git(p, &["commit", "-qm", "init"]).await;
    repo
}

fn ms(from: Instant, to: Instant) -> f64 {
    to.saturating_duration_since(from).as_secs_f64() * 1000.0
}

/// One thread through three turns in `repo`, timed.
async fn one_run(repo: &Path) -> Vec<(&'static str, f64)> {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "context.projectContext": false }"#,
    )
    .unwrap();
    let events = Arc::new(Clocked::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        events.clone(),
    )
    .unwrap();
    let model = Arc::new(ClockedModel {
        script: Mutex::new(script()),
        calls: Mutex::default(),
        subagent_first: Mutex::default(),
    });
    use_model(&engine, model.clone());
    let project = engine.add_project(repo.to_str().unwrap()).await.unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };

    let created = Instant::now();
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Look around", options))
        .await
        .unwrap();
    // Queued while the first turn runs: it starts as soon as the thread is free.
    engine
        .send_message(&thread, NewMessage::new("Next", MessageMode::Queue))
        .unwrap();
    let checkpoint = |turn: u32| {
        let thread = thread.clone();
        move |e: &Envelope| {
            e.agent_id == thread
                && matches!(e.event, AgentEvent::Checkpoint { turn: t, .. } if t == turn)
        }
    };
    let idle = events.when("idle", |e| is_idle(e, &thread)).await;
    let first_checkpoint = events.when("checkpoint 1", checkpoint(1)).await;
    events.when("checkpoint 2", checkpoint(2)).await;
    let sent = Instant::now();
    engine
        .send_message(&thread, NewMessage::new("Again", MessageMode::Queue))
        .unwrap();
    events.when("checkpoint 3", checkpoint(3)).await;
    engine.shutdown();

    let calls = model.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 9, "every scripted reply was asked for");
    let subagent = model
        .subagent_first
        .lock()
        .unwrap()
        .expect("the subagent ran");
    let step = |i: usize| ms(calls[i].answered, calls[i + 1].arrived);
    vec![
        ("new thread -> first request", ms(created, calls[0].arrived)),
        ("step: 4 parallel reads", step(0)),
        ("step: write_file", step(1)),
        ("step: write_file again", step(2)),
        ("step: bash ls", step(3)),
        ("step: bash ls again", step(4)),
        (
            "task -> subagent's first request",
            ms(calls[5].answered, subagent),
        ),
        ("step: task (subagent)", step(5)),
        ("last reply -> idle", ms(calls[6].answered, idle)),
        (
            "last reply -> checkpoint",
            ms(calls[6].answered, first_checkpoint),
        ),
        ("last reply -> queued turn's request", step(6)),
        (
            "message to idle thread -> request",
            ms(sent, calls[8].arrived),
        ),
    ]
}

/// Median and slowest of `runs` threads in a repository with `bulk` extra files.
async fn report(bulk: usize, runs: usize) {
    let repo = repository(bulk).await;
    let mut measured = Vec::new();
    for _ in 0..runs {
        measured.push(one_run(repo.path()).await);
    }
    println!(
        "\n{} files, {runs} runs; ms outside the model   median    slowest",
        bulk + 2
    );
    for (i, (label, _)) in measured[0].iter().enumerate() {
        let mut values: Vec<f64> = measured.iter().map(|run| run[i].1).collect();
        values.sort_by(f64::total_cmp);
        let (median, slowest) = (values[values.len() / 2], values[values.len() - 1]);
        println!("{label:<40} {median:>8.1} {slowest:>9.1}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a timing probe, not a check: run it with --ignored --nocapture"]
async fn turn_timing() {
    report(0, 7).await;
    report(20_000, 3).await;
}
