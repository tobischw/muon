//! Persistent command hooks (manifest `persistent`): the command starts once
//! and stays running, answering one hook input per line. A hook written for
//! Node pays Node's start-up (about 40 ms) once, not before every tool call
//! it checks.
//!
//! Muon writes each input as one line of JSON on stdin, with
//! `MUON_HOOK_PERSISTENT=1` in the environment, and reads one line of JSON
//! back: `{"exitCode": 0, "stdout": "…", "stderr": "…"}`, what a one-shot
//! run would have ended with. Both kinds go through [`command::exit`], so
//! they decide the same way. A process serves one command, folder and
//! environment (the agent's worktree, the extension's settings), so it sees
//! exactly what a one-shot run would. It's stopped when it doesn't answer in
//! time, answers something else, or the turn is stopped mid-call; when it
//! has been idle for [`IDLE`]; and with Muon, whose end closes its stdin.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::command::{self, Exit};
use crate::processes::signal_group;

/// Set for a persistent hook's process, so one script can serve both ways.
pub const PERSISTENT_VAR: &str = "MUON_HOOK_PERSISTENT";
/// A process nobody has called for this long is stopped.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// How long a process that stopped answering gets to report how it ended.
const EXIT_GRACE: Duration = Duration::from_secs(1);

/// The same command in the same folder with the same environment shares a process.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    command: String,
    cwd: PathBuf,
    env: Vec<(String, OsString)>,
}

/// A key's process, if it's running. The lock is held for a whole call, so
/// calls to one process take turns and every answer reaches its own call.
type Slot = Arc<tokio::sync::Mutex<Option<Process>>>;

/// Every key's slot. A slot is a few bytes once its process stops, so they're kept.
static SLOTS: LazyLock<Mutex<HashMap<Key, Slot>>> = LazyLock::new(Mutex::default);

struct Process {
    child: Child,
    stdin: ChildStdin,
    answers: Lines<BufReader<ChildStdout>>,
    /// Its own stderr (start-up errors), kept for why it stopped.
    stderr: JoinHandle<String>,
    /// Calls answered, so an idle timer can tell whether another came since.
    answered: u64,
}

/// One answer: how a one-shot run of the hook would have ended.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    exit_code: i32,
    #[serde(default)]
    stdout: String,
    #[serde(default)]
    stderr: String,
}

/// What came of asking a process.
enum Heard {
    Answer(Answer),
    /// It closed stdout or stdin: it has ended.
    Ended,
    /// It wrote something other than an answer.
    Garbled(String),
}

/// Run `command` as a persistent hook with `input`, starting its process if
/// it isn't running. Ends like [`command::run`].
pub async fn run(
    command: &str,
    cwd: &Path,
    env: &[(&str, OsString)],
    input: &str,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Exit {
    let key = Key {
        command: command.to_owned(),
        cwd: cwd.to_path_buf(),
        env: env
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect(),
    };
    let slot = SLOTS
        .lock()
        .expect("persistent hooks lock")
        .entry(key)
        .or_default()
        .clone();
    let mut held = slot.lock().await;
    let mut process = match held.take() {
        Some(process) => process,
        None => match start(command, cwd, env) {
            Ok(process) => process,
            Err(e) => return command::failed(format!("couldn't start: {e}")),
        },
    };
    let heard = tokio::select! {
        heard = tokio::time::timeout(timeout, ask(&mut process, input)) => heard,
        _ = cancel.cancelled() => {
            stop(process);
            return command::failed("stopped".into());
        }
    };
    match heard {
        Ok(Heard::Answer(answer)) => {
            process.answered += 1;
            let answered = process.answered;
            *held = Some(process);
            drop(held);
            stop_when_idle(slot, answered);
            command::exit(Some(answer.exit_code), answer.stdout, answer.stderr)
        }
        Ok(Heard::Ended) => ended(process).await,
        Ok(Heard::Garbled(line)) => {
            stop(process);
            command::failed(format!(
                "answered with something other than a hook answer: {line}"
            ))
        }
        Err(_) => {
            stop(process);
            command::failed(format!("timed out after {} s", timeout.as_secs()))
        }
    }
}

fn start(command: &str, cwd: &Path, env: &[(&str, OsString)]) -> std::io::Result<Process> {
    let mut shell = Command::new("/bin/sh");
    crate::child_env::scrub(shell.as_std_mut());
    let mut child = shell
        .arg("-c")
        .arg(command)
        .current_dir(cwd)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .env(PERSISTENT_VAR, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()?;
    let stdin = child.stdin.take().expect("piped stdin");
    let answers = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
    let stderr = tokio::spawn(command::read_capped(
        child.stderr.take().expect("piped stderr"),
    ));
    Ok(Process {
        child,
        stdin,
        answers,
        stderr,
        answered: 0,
    })
}

async fn ask(process: &mut Process, input: &str) -> Heard {
    // `input` is JSON from serde, which never holds a raw newline.
    let line = format!("{input}\n");
    if process.stdin.write_all(line.as_bytes()).await.is_err()
        || process.stdin.flush().await.is_err()
    {
        return Heard::Ended;
    }
    match process.answers.next_line().await {
        Ok(Some(line)) => match serde_json::from_str(&line) {
            Ok(answer) => Heard::Answer(answer),
            Err(_) => Heard::Garbled(line.chars().take(200).collect()),
        },
        Ok(None) | Err(_) => Heard::Ended,
    }
}

/// A process that ended without answering: failed, with its exit code and
/// stderr as a one-shot run's failure reads. Deciding takes an answer, so
/// ending with 0 or 2 doesn't proceed or block.
async fn ended(mut process: Process) -> Exit {
    let code = match tokio::time::timeout(EXIT_GRACE, process.child.wait()).await {
        Ok(Ok(status)) => status.code(),
        _ => {
            stop(process);
            return command::failed("stopped answering".into());
        }
    };
    let stderr = command::collect(process.stderr).await;
    match command::exit(code, String::new(), stderr) {
        Exit::Proceed { .. } | Exit::Block { .. } => {
            command::failed("ended without answering".into())
        }
        failed => failed,
    }
}

fn stop(process: Process) {
    signal_group(process.child.id(), libc::SIGKILL);
    process.stderr.abort();
}

/// Stop the slot's process if nothing calls it for [`IDLE`] after the
/// `answered`th call.
fn stop_when_idle(slot: Slot, answered: u64) {
    tokio::spawn(async move {
        tokio::time::sleep(IDLE).await;
        let mut held = slot.lock().await;
        if held.as_ref().is_some_and(|p| p.answered == answered)
            && let Some(process) = held.take()
        {
            stop(process);
        }
    });
}
