use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;

/// Keeps every update.
#[derive(Default)]
struct Recorder {
    changes: Mutex<Vec<ProcessInfo>>,
    chunks: Mutex<Vec<(u64, u64, String)>>,
}

impl ProcessObserver for Recorder {
    fn changed(&self, process: &ProcessInfo) {
        self.changes.lock().unwrap().push(process.clone());
    }
    fn output(&self, _process: &ProcessInfo, offset: u64, end: u64, text: String) {
        self.chunks.lock().unwrap().push((offset, end, text));
    }
}

impl Recorder {
    fn output(&self) -> String {
        let chunks = self.chunks.lock().unwrap();
        chunks.iter().map(|(_, _, text)| text.as_str()).collect()
    }
}

struct Setup {
    dir: tempfile::TempDir,
    processes: Processes,
    recorder: Arc<Recorder>,
}

fn setup() -> Setup {
    let recorder = Arc::new(Recorder::default());
    Setup {
        dir: tempfile::tempdir().unwrap(),
        processes: Processes::new(recorder.clone()),
        recorder,
    }
}

impl Setup {
    fn start(&self, command: &str, background: bool, thread: &str) -> ProcessHandle {
        self.scope(thread).start(command, background).unwrap()
    }

    fn scope(&self, thread: &str) -> Scope {
        Scope {
            processes: self.processes.clone(),
            owner: Owner {
                agent: "a".into(),
                thread: thread.into(),
                call: Some("c1".into()),
            },
            cwd: self.dir.path().to_path_buf(),
            env: Vec::new(),
            log_dir: self.dir.path().join("logs"),
        }
    }
}

async fn finished_within(handle: &ProcessHandle, secs: u64) {
    tokio::time::timeout(Duration::from_secs(secs), handle.finished())
        .await
        .expect("the process didn't end in time");
}

async fn wait_until(what: &str, check: impl Fn() -> bool) {
    for _ in 0..200 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

/// Wait until a signalled group is gone: its processes end, and are reaped,
/// a moment after the signal, which a busy machine stretches.
async fn ended(pid: Option<u32>) {
    wait_until("the group to end", || !group_alive(pid)).await;
}

#[tokio::test]
async fn output_streams_in_order_and_is_logged() {
    let s = setup();
    let process = s.start("echo one; echo two >&2; sleep 0.2; echo three", false, "t");
    finished_within(&process, 5).await;
    assert_eq!(process.info().status, ProcessStatus::Exited { code: 0 });
    assert_eq!(s.recorder.output(), "one\ntwo\nthree\n");
    let chunks = s.recorder.chunks.lock().unwrap().clone();
    assert!(chunks.len() >= 2, "batched, but not into one: {chunks:?}");
    assert!(chunks.windows(2).all(|w| w[0].1 == w[1].0), "contiguous");
    let log = read_log(&s.dir.path().join(format!("logs/{}.log", process.id())));
    assert_eq!((log.head.as_str(), log.end), ("one\ntwo\nthree\n", 14));
    let changes = s.recorder.changes.lock().unwrap();
    assert_eq!(changes.first().unwrap().status, ProcessStatus::Running);
    assert!(changes.last().unwrap().ended_at.is_some());
}

#[tokio::test]
async fn background_processes_keep_running_until_stopped() {
    let s = setup();
    let process = s.start("echo ready; sleep 30", true, "t");
    wait_until("output", || s.recorder.output() == "ready\r\n").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(process.info().status, ProcessStatus::Running);
    assert_eq!(s.processes.running("t").len(), 1);

    s.processes.stop(process.id()).await.unwrap();
    assert_eq!(process.info().status, ProcessStatus::Killed);
    ended(process.info().pid).await;
    assert!(s.processes.running("t").is_empty());
    assert!(s.processes.stop(process.id()).await.is_err());
}

#[tokio::test]
async fn whatever_a_background_shell_left_running_stays_tracked() {
    let s = setup();
    let process = s.start("sleep 30 & echo started", true, "t");
    wait_until("output", || s.recorder.output() == "started\r\n").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(process.info().status, ProcessStatus::Running);
    s.processes.stop(process.id()).await.unwrap();
    assert_eq!(process.info().status, ProcessStatus::Killed);
    ended(process.info().pid).await;
}

#[tokio::test]
async fn a_job_that_ignores_sigterm_and_hangups_is_still_killed() {
    let s = setup();
    // The shell itself ends on SIGTERM; the job it left behind shrugs that off, and the hangup.
    let process = s.start("(trap '' TERM HUP; sleep 30) & echo started", true, "t");
    wait_until("output", || s.recorder.output() == "started\r\n").await;
    s.processes.stop(process.id()).await.unwrap();
    assert_eq!(process.info().status, ProcessStatus::Killed);
    ended(process.info().pid).await;
}

#[tokio::test]
async fn stopping_a_thread_stops_only_its_processes() {
    let s = setup();
    let first = s.start("sleep 30", true, "t1");
    let second = s.start("sleep 30", true, "t1");
    let other = s.start("sleep 30", true, "t2");
    s.processes.stop_thread("t1").await;
    assert_eq!(first.info().status, ProcessStatus::Killed);
    assert_eq!(second.info().status, ProcessStatus::Killed);
    assert_eq!(other.info().status, ProcessStatus::Running);
    s.processes.shutdown();
    assert_eq!(other.info().status, ProcessStatus::Killed);
    ended(other.info().pid).await;
}

#[tokio::test]
async fn ports_are_reported_as_they_are_announced() {
    let s = setup();
    let process = s.start(
        "printf 'Local: http://localhost:\\033[1m5173\\033[22m/\\n'; sleep 30",
        true,
        "t",
    );
    wait_until("the port", || process.info().ports == [5173]).await;
    assert!(
        s.recorder
            .changes
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.ports == [5173])
    );
    process.kill(ProcessStatus::Killed);
    finished_within(&process, 5).await;
}

#[tokio::test]
async fn background_processes_read_typed_input() {
    let s = setup();
    let process = s.start("read line; echo \"got $line\"", true, "t");
    s.processes
        .write_input(process.id(), "hello\n")
        .await
        .unwrap();
    finished_within(&process, 5).await;
    // The terminal echoes what's typed, as any terminal does.
    assert_eq!(s.recorder.output(), "hello\r\ngot hello\r\n");
    assert!(s.processes.write_input(process.id(), "x").await.is_err());

    let foreground = s.start("sleep 30", false, "t");
    let refused = s.processes.write_input(foreground.id(), "x").await;
    assert!(refused.unwrap_err().contains("Only background"));
    foreground.kill(ProcessStatus::TimedOut);
    finished_within(&foreground, 5).await;
    assert_eq!(foreground.info().status, ProcessStatus::TimedOut);
}

#[tokio::test]
async fn agents_read_what_is_new() {
    let s = setup();
    let process = s.start("echo first; sleep 0.3; echo second", false, "t");
    wait_until("first line", || s.recorder.output() == "first\n").await;
    let (first, end) = process.read_new(None, 1000);
    assert_eq!((first.into_text(), end), ("first\n".to_owned(), 6));
    finished_within(&process, 5).await;
    assert_eq!(process.read_new(None, 1000).0.into_text(), "second\n");
    assert_eq!(
        process.read_new(Some(0), 4).0.into_text(),
        "… 9 bytes omitted …\nond\n"
    );
}

#[test]
fn unfinished_characters_wait_for_the_rest() {
    let euro = "€".as_bytes();
    assert_eq!(complete_utf8_len(b"abc"), 3);
    assert_eq!(complete_utf8_len(&[b'a', euro[0], euro[1]]), 1);
    assert_eq!(complete_utf8_len(&[b'a', euro[0], euro[1], euro[2]]), 4);
    assert_eq!(complete_utf8_len(&[]), 0);
}

#[tokio::test]
async fn background_processes_run_on_a_terminal_and_keep_their_colors() {
    let s = setup();
    let process = s.start(
        "test -t 1 && printf '\\033[32mtty\\033[0m %s\\n' \"$TERM\"; sleep 30",
        true,
        "t",
    );
    let raw = "\x1b[32mtty\x1b[0m xterm-256color\r\n";
    wait_until("output", || s.recorder.output() == raw).await;
    // The view gets the bytes as printed; agents read plain text.
    assert_eq!(process.log().head, raw);
    let (read, _) = process.read_new(None, 1000);
    assert_eq!(read.into_text(), "tty xterm-256color\n");
    process.kill(ProcessStatus::Killed);
    finished_within(&process, 5).await;
}

#[tokio::test]
async fn terminals_follow_their_view_size() {
    let s = setup();
    let process = s.start(
        "trap 'stty size; exit' WINCH; echo ready; while :; do sleep 0.05; done",
        true,
        "t",
    );
    wait_until("ready", || s.recorder.output() == "ready\r\n").await;
    s.processes.resize(process.id(), 90, 20).unwrap();
    finished_within(&process, 5).await;
    assert_eq!(s.recorder.output(), "ready\r\n20 90\r\n");
    assert!(s.processes.resize(process.id(), 90, 20).is_err());
}

#[tokio::test]
async fn ctrl_c_interrupts_and_ctrl_d_ends_input() {
    let s = setup();
    let server = s.start("echo ready; sleep 30", true, "t");
    wait_until("ready", || s.recorder.output() == "ready\r\n").await;
    s.processes.write_input(server.id(), "\x03").await.unwrap();
    finished_within(&server, 5).await;
    assert_ne!(server.info().status, ProcessStatus::Exited { code: 0 });

    let reader = s.start("cat > got.txt; echo closed", true, "t");
    s.processes
        .write_input(reader.id(), "line\n\x04")
        .await
        .unwrap();
    finished_within(&reader, 5).await;
    assert_eq!(reader.info().status, ProcessStatus::Exited { code: 0 });
    let got = std::fs::read_to_string(s.dir.path().join("got.txt")).unwrap();
    assert_eq!(got, "line\n");
}

#[tokio::test]
async fn foreground_commands_have_no_terminal() {
    let s = setup();
    let process = s.start("test -t 1 || echo pipe", false, "t");
    finished_within(&process, 5).await;
    assert_eq!(s.recorder.output(), "pipe\n");
}

#[tokio::test]
async fn user_terminals_are_hidden_from_agents() {
    let s = setup();
    let scope = s.scope("t");
    let terminal = scope.open_terminal(None).unwrap();
    let info = terminal.info();
    assert!(info.terminal && info.background);
    assert!(scope.running().is_empty());
    assert!(scope.get(terminal.id()).is_none());
    assert_eq!(s.processes.running("t").len(), 1);

    s.processes
        .write_input(terminal.id(), "exit\n")
        .await
        .unwrap();
    finished_within(&terminal, 10).await;
    assert_eq!(terminal.info().status, ProcessStatus::Exited { code: 0 });
}

#[tokio::test]
async fn shared_terminals_are_seen_by_every_agent_of_their_thread_only() {
    let s = setup();
    let terminal = s.scope("t").open_terminal(None).unwrap();
    let id = terminal.id().to_owned();
    // A subagent works in its thread's scope under its own agent id.
    let subagent = Scope {
        owner: Owner {
            agent: "sub".into(),
            thread: "t".into(),
            call: None,
        },
        ..s.scope("t")
    };
    let other_thread = s.scope("u");
    assert!(subagent.get(&id).is_none() && subagent.shared_terminal(&id).is_none());

    let shared = s.processes.share(&id, true).unwrap().expect("a change");
    assert!(shared.shared);
    assert_eq!(s.processes.share(&id, true), Ok(None));
    assert!(subagent.shared_terminal(&id).is_some());
    assert_eq!(subagent.running().len(), 1);
    assert!(other_thread.get(&id).is_none());

    s.processes.share(&id, false).unwrap();
    assert!(subagent.get(&id).is_none() && subagent.running().is_empty());
    let agents_process = s.start("echo hi", false, "t");
    assert!(s.processes.share(agents_process.id(), true).is_err());

    s.processes.stop(&id).await.unwrap();
    assert!(s.processes.share(&id, true).is_err());
    // Its log is kept apart from the agents' processes, which agents read by id.
    let log_dir = s.dir.path().join("logs");
    assert_eq!(
        logs_of(&log_dir, &terminal.info()),
        log_dir.join("terminals").join(format!("{id}.log"))
    );
}

#[tokio::test]
async fn terminals_report_what_runs_in_their_foreground() {
    let s = setup();
    let terminal = s.scope("t").open_terminal(None).unwrap();
    let id = terminal.id().to_owned();
    s.processes.write_input(&id, "sleep 30\n").await.unwrap();
    let running = || terminal.info().foreground.as_deref() == Some("sleep");
    for _ in 0..100 {
        if running() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(running(), "{:?}", terminal.info().foreground);
    assert!(
        s.recorder
            .changes
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.foreground.is_some())
    );
    // ^C ends it; the shell is back at its prompt.
    s.processes.write_input(&id, "\u{3}").await.unwrap();
    for _ in 0..100 {
        if terminal.info().foreground.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(terminal.info().foreground, None);
    s.processes.stop(&id).await.unwrap();
}

#[tokio::test]
async fn background_commands_keep_their_exit_status() {
    let s = setup();
    let process = s.start("echo hi; exit 4", true, "t");
    finished_within(&process, 5).await;
    assert_eq!(process.info().status, ProcessStatus::Exited { code: 4 });
    let process = s.start("false", true, "t");
    finished_within(&process, 5).await;
    assert_eq!(process.info().status, ProcessStatus::Exited { code: 1 });
}
