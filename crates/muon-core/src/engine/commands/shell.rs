//! Running an extension's shell command: `bash -lc` in the chosen folder, with
//! Muon's variables set and a time limit, keeping the end of its output.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::process::Command;

use crate::protocol::ExtensionCommandOutput;

/// Output kept, from the end: the last lines are what the user wants to see.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
/// How long to keep reading after the shell exits, for output still in flight
/// from something it left running.
const PIPE_GRACE: Duration = Duration::from_secs(1);

/// Run `command` with stdout and stderr interleaved as they were printed.
pub(super) async fn run(
    command: &str,
    cwd: &Path,
    env: &[(&str, &str)],
    timeout: Duration,
) -> Result<ExtensionCommandOutput> {
    let (reader, writer) = std::io::pipe().context("Couldn't create a pipe")?;
    let mut shell = Command::new("bash");
    crate::child_env::scrub(shell.as_std_mut());
    let mut child = shell
        .arg("-lc")
        .arg(command)
        .current_dir(cwd)
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        // Its own group, so a timeout stops everything it started.
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("Couldn't run {command}"))?;
    // Without the `Command`'s copies, the child holds the only write ends.
    drop(shell);
    let group = child.id();
    let mut output = tokio::task::spawn_blocking(move || read_tail(reader));

    let (exit_code, timed_out) = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(status) => (status.ok().and_then(|s| s.code()), false),
        Err(_) => {
            kill_group(group);
            (None, true)
        }
    };
    let text = match tokio::time::timeout(PIPE_GRACE, &mut output).await {
        Ok(text) => text?,
        // Something it started in the background still holds the output.
        Err(_) => {
            kill_group(group);
            output.await?
        }
    };
    Ok(ExtensionCommandOutput {
        exit_code,
        output: text,
        timed_out,
    })
}

/// Everything `pipe` delivers until it closes, keeping the last
/// [`MAX_OUTPUT_BYTES`].
fn read_tail(mut pipe: impl Read) -> String {
    let mut tail = VecDeque::new();
    let mut omitted = false;
    let mut chunk = [0u8; 8192];
    while let Ok(n @ 1..) = pipe.read(&mut chunk) {
        tail.extend(&chunk[..n]);
        let excess = tail.len().saturating_sub(MAX_OUTPUT_BYTES);
        omitted |= excess > 0;
        tail.drain(..excess);
    }
    let text = String::from_utf8_lossy(&Vec::from(tail)).into_owned();
    if omitted {
        format!("… earlier output omitted …\n{text}")
    } else {
        text
    }
}

fn kill_group(pid: Option<u32>) {
    // Never 0 or 1: killpg(0) would signal Muon's own group.
    let Some(group) = pid
        .and_then(|p| libc::pid_t::try_from(p).ok())
        .filter(|p| *p > 1)
    else {
        return;
    };
    // SAFETY: killpg only sends a signal; it has no memory-safety preconditions.
    unsafe { libc::killpg(group, libc::SIGKILL) };
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(20);

    #[tokio::test]
    async fn runs_in_the_folder_with_the_variables_set() {
        let dir = tempfile::tempdir().unwrap();
        let out = run(
            "pwd; echo \"$MUON_THREAD\"; echo oops >&2; exit 4",
            dir.path(),
            &[("MUON_THREAD", "t_1")],
            TIMEOUT,
        )
        .await
        .unwrap();
        let cwd = dir.path().canonicalize().unwrap();
        assert_eq!(out.output, format!("{}\nt_1\noops\n", cwd.display()));
        assert_eq!(out.exit_code, Some(4));
        assert!(!out.timed_out);
    }

    #[tokio::test]
    async fn stops_at_the_time_limit() {
        let dir = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        let out = run(
            "echo started; sleep 30",
            dir.path(),
            &[],
            Duration::from_millis(500),
        )
        .await
        .unwrap();
        assert!(out.timed_out);
        assert_eq!(out.exit_code, None);
        assert_eq!(out.output, "started\n");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn keeps_the_end_of_long_output() {
        let dir = tempfile::tempdir().unwrap();
        let out = run("seq 1 100000", dir.path(), &[], TIMEOUT).await.unwrap();
        assert!(out.output.starts_with("… earlier output omitted …\n"));
        assert!(out.output.ends_with("99999\n100000\n"));
        assert!(out.output.len() <= MAX_OUTPUT_BYTES + 64);
    }

    #[tokio::test]
    async fn does_not_wait_for_what_it_left_running() {
        let dir = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        let out = run("sleep 30 & echo done", dir.path(), &[], TIMEOUT)
            .await
            .unwrap();
        assert_eq!((out.exit_code, out.output.as_str()), (Some(0), "done\n"));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
