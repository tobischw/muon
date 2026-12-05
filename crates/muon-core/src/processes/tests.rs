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
        let scope = Scope {
            processes: self.processes.clone(),
            owner: Owner {
                agent: "a".into(),
                thread: thread.into(),
                call: Some("c1".into()),
            },
            cwd: self.dir.path().to_path_buf(),
            env: Vec::new(),
            log_dir: self.dir.path().join("logs"),
        };
        scope.start(command, background).unwrap()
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
    wait_until("output", || s.recorder.output() == "ready\n").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(process.info().status, ProcessStatus::Running);
    assert_eq!(s.processes.running("t").len(), 1);

    s.processes.stop(process.id()).await.unwrap();
    assert_eq!(process.info().status, ProcessStatus::Killed);
    assert!(!group_alive(process.info().pid));
    assert!(s.processes.running("t").is_empty());
    assert!(s.processes.stop(process.id()).await.is_err());
}

#[tokio::test]
async fn whatever_a_background_shell_left_running_stays_tracked() {
    let s = setup();
    let process = s.start("sleep 30 & echo started", true, "t");
    wait_until("output", || s.recorder.output() == "started\n").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(process.info().status, ProcessStatus::Running);
    s.processes.stop(process.id()).await.unwrap();
    assert_eq!(process.info().status, ProcessStatus::Killed);
    assert!(!group_alive(process.info().pid));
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
    assert!(!group_alive(other.info().pid));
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
async fn background_processes_read_input() {
    let s = setup();
    let process = s.start("read line; echo \"got $line\"", true, "t");
    s.processes
        .write_input(process.id(), "hello\n")
        .await
        .unwrap();
    finished_within(&process, 5).await;
    assert_eq!(s.recorder.output(), "got hello\n");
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
    let process = s.start("echo first; sleep 0.3; echo second", true, "t");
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
