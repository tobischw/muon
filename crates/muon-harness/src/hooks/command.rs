//! Running one command hook: `/bin/sh -c <command>` in the agent's worktree
//! with the input as JSON on stdin.
//!
//! This doesn't go through the processes registry: a hook needs stdin and
//! separate stdout and stderr (the registry merges them and gives foreground
//! commands no stdin), and a hook runs on every matching tool call, which
//! would bury the agent's own commands in the processes panel.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use super::BLOCK_EXIT_CODE;
use crate::processes::signal_group;

/// Kept of each of stdout and stderr; the rest is read and dropped.
const MAX_OUTPUT: usize = 256 * 1024;
/// How long to keep reading after the shell exits, in case something it
/// started in the background still holds the pipes.
const PIPE_GRACE: Duration = Duration::from_secs(1);
/// The exit code of a shell that couldn't find the program.
const NOT_FOUND_EXIT_CODE: i32 = 127;

/// How a command hook ended, before its stdout is interpreted.
#[derive(Debug, PartialEq, Eq)]
pub enum Exit {
    /// Exit code 0: proceed, with stdout to parse.
    Proceed { stdout: String },
    /// Exit code 2: block, with stderr as the reason.
    Block { stderr: String },
    /// Didn't start, timed out or exited with another code. Logged, and
    /// treated as "proceed".
    Failed {
        message: String,
        missing_program: bool,
    },
}

pub async fn run(
    command: &str,
    cwd: &Path,
    env: &[(&str, OsString)],
    input: &str,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Exit {
    let mut shell = Command::new("/bin/sh");
    crate::child_env::scrub(shell.as_std_mut());
    let mut child = match shell
        .arg("-c")
        .arg(command)
        .current_dir(cwd)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(e) => return failed(format!("couldn't start: {e}")),
    };
    let pid = child.id();
    let stdout = tokio::spawn(read_capped(child.stdout.take().expect("piped stdout")));
    let stderr = tokio::spawn(read_capped(child.stderr.take().expect("piped stderr")));
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.as_bytes().to_vec();
        // A hook that doesn't read its input closes the pipe early; that's fine.
        tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
        });
    }

    let cut_short = |why: String| {
        signal_group(pid, libc::SIGKILL);
        stdout.abort();
        stderr.abort();
        failed(why)
    };
    let status = tokio::select! {
        ended = tokio::time::timeout(timeout, child.wait()) => match ended {
            Ok(Ok(status)) => status,
            Ok(Err(e)) => return failed(format!("couldn't wait for it: {e}")),
            Err(_) => return cut_short(format!("timed out after {} s", timeout.as_secs())),
        },
        _ = cancel.cancelled() => return cut_short("stopped".into()),
    };
    let stdout = collect(stdout).await;
    let stderr = collect(stderr).await;
    exit(status.code(), stdout, stderr)
}

/// What a hook that ended with `code` (`None`: killed by a signal) decided.
pub(super) fn exit(code: Option<i32>, stdout: String, stderr: String) -> Exit {
    match code {
        Some(0) => Exit::Proceed { stdout },
        Some(BLOCK_EXIT_CODE) => Exit::Block { stderr },
        Some(code) => Exit::Failed {
            message: match stderr.trim() {
                "" => format!("exit code {code}"),
                why => format!("exit code {code}: {}", last_line(why)),
            },
            missing_program: code == NOT_FOUND_EXIT_CODE,
        },
        None => failed("killed by a signal".into()),
    }
}

pub(super) fn failed(message: String) -> Exit {
    Exit::Failed {
        message,
        missing_program: false,
    }
}

pub(super) async fn read_capped(mut pipe: impl AsyncRead + Unpin) -> String {
    let mut kept = Vec::new();
    let _ = (&mut pipe)
        .take(MAX_OUTPUT as u64)
        .read_to_end(&mut kept)
        .await;
    // Keep draining so a chatty hook never blocks on a full pipe.
    let _ = tokio::io::copy(&mut pipe, &mut tokio::io::sink()).await;
    String::from_utf8_lossy(&kept).into_owned()
}

pub(super) async fn collect(reader: tokio::task::JoinHandle<String>) -> String {
    let abort = reader.abort_handle();
    match tokio::time::timeout(PIPE_GRACE, reader).await {
        Ok(Ok(text)) => text,
        _ => {
            abort.abort();
            String::new()
        }
    }
}

fn last_line(text: &str) -> &str {
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or(text)
}
