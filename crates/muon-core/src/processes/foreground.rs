//! What runs in a user's terminal: the program in its foreground, or
//! nothing while the shell waits at its prompt. It's what the terminal's row
//! shows, and whether its thread counts as still running something.
//!
//! The terminal says which process group has the foreground (`tcgetpgrp`),
//! which is cheap enough to ask every second; the program's name is looked
//! up only when that changes.

use std::sync::Arc;
use std::time::Duration;

use super::{Entry, Shared};
use crate::protocol::ProcessStatus;

/// How often a terminal's foreground is checked.
const CHECK_EVERY: Duration = Duration::from_secs(1);

/// Follow a terminal's foreground program until it ends, reporting each change.
pub(super) async fn follow(shared: Arc<Shared>, entry: Arc<Entry>) {
    let Some(pty) = entry.pty.clone() else {
        return;
    };
    let mut group = None;
    loop {
        tokio::select! {
            () = entry.done.cancelled() => return,
            () = tokio::time::sleep(CHECK_EVERY) => {}
        }
        let now = pty
            .foreground_group()
            .filter(|g| u32::try_from(*g).ok() != entry.pid);
        if now == group {
            continue;
        }
        group = now;
        let program = now.and_then(program_name);
        let info = {
            let mut state = entry.state();
            if state.info.status != ProcessStatus::Running || state.info.foreground == program {
                continue;
            }
            state.info.foreground = program;
            state.info.clone()
        };
        shared.observer.changed(&info);
    }
}

/// A running process's program name, e.g. `vim`.
#[cfg(target_os = "macos")]
fn program_name(pid: libc::pid_t) -> Option<String> {
    let mut name = [0u8; 256];
    // SAFETY: proc_name writes at most `name.len()` bytes into the buffer.
    let len = unsafe { libc::proc_name(pid, name.as_mut_ptr().cast(), name.len() as u32) };
    let len = usize::try_from(len).ok().filter(|n| *n > 0)?;
    Some(String::from_utf8_lossy(&name[..len]).into_owned())
}

#[cfg(not(target_os = "macos"))]
fn program_name(pid: libc::pid_t) -> Option<String> {
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(name.trim_end().to_owned()).filter(|n| !n.is_empty())
}
