//! The engine's side of process tracking: reporting process changes as
//! persisted agent events and their output as transient engine events, the
//! commands the UI calls, sharing the user's terminals with a thread's
//! agents, and marking processes Muon lost when it last quit.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};

use super::agent::Agent;
use super::emitter::{ACTOR, Emitter};
use super::{Engine, Inner};
use crate::processes::{Owner, ProcessObserver, Scope, logs_of, read_log, signal_group};
use crate::protocol::{
    AgentEvent, EngineEvent, Envelope, ProcessId, ProcessInfo, ProcessLog, ProcessStatus, now_ms,
};
use crate::tools::shell_env;

/// Reports process changes as `ProcessUpdated` (kept in the thread's log, so
/// the list replays) and output as `ProcessOutput` (never kept: the
/// process's own log file holds it).
pub(super) struct Reporter(pub Arc<Emitter>);

impl ProcessObserver for Reporter {
    fn changed(&self, process: &ProcessInfo) {
        let event = AgentEvent::ProcessUpdated {
            process: process.clone(),
        };
        self.0.emit(&process.thread_id, &process.agent_id, event);
    }

    fn output(&self, process: &ProcessInfo, offset: u64, end: u64, text: String) {
        self.0.engine_event(EngineEvent::ProcessOutput {
            process_id: process.id.clone(),
            thread_id: process.thread_id.clone(),
            offset,
            end,
            text,
        });
    }
}

impl Inner {
    /// How `agent`'s commands run: in its worktree, tracked for its thread.
    /// `call` is the tool call running them, if any.
    pub(super) fn process_scope(&self, agent: &Agent, call: Option<&str>) -> Scope {
        let roots = self.roots(agent);
        Scope {
            processes: self.processes.clone(),
            owner: Owner {
                agent: agent.info.id.clone(),
                thread: agent.info.root_id.clone(),
                call: call.map(str::to_owned),
            },
            env: shell_env(&roots),
            cwd: roots.cwd,
            log_dir: self.store.process_logs_dir(&agent.info.root_id),
        }
    }

    /// Mark processes that were running when Muon last quit (or crashed) as
    /// killed. Quitting normally stops them all, but after a crash one can
    /// still be running: those are stopped now (see [`stop_if_still_ours`]).
    pub(super) fn mark_lost_processes(&self) {
        let lost: Vec<ProcessInfo> = self.emitter.read(|events| {
            latest_processes(events)
                .into_values()
                .filter(|p| p.status == ProcessStatus::Running)
                .collect()
        });
        for mut process in lost {
            let survivor = process.clone();
            self.runtime
                .spawn(async move { stop_if_still_ours(&survivor).await });
            process.status = ProcessStatus::Killed;
            process.ended_at = Some(now_ms());
            process.foreground = None;
            let (thread, agent) = (process.thread_id.clone(), process.agent_id.clone());
            self.emitter
                .emit(&thread, &agent, AgentEvent::ProcessUpdated { process });
        }
    }

    fn process_info(&self, id: &str) -> Option<ProcessInfo> {
        self.emitter
            .read(|events| latest_processes(events).remove(id))
    }
}

impl Engine {
    /// The latest record of process `id`: from memory while this session
    /// keeps it, else from the log.
    pub fn process(&self, id: &str) -> Option<ProcessInfo> {
        match self.inner.processes.get(id) {
            Some(process) => Some(process.info()),
            None => self.inner.process_info(id),
        }
    }

    /// Every tracked process, or one thread's: running first, then the most
    /// recently started.
    pub fn list_processes(&self, thread: Option<&str>) -> Vec<ProcessInfo> {
        let mut processes: Vec<ProcessInfo> = self
            .inner
            .emitter
            .read(latest_processes)
            .into_values()
            .filter(|p| thread.is_none_or(|t| p.thread_id == t))
            .collect();
        processes.sort_by_key(|p| {
            (
                p.status != ProcessStatus::Running,
                std::cmp::Reverse(p.started_at),
            )
        });
        processes
    }

    /// What a process printed: from memory while this session keeps it,
    /// else from its log file.
    pub fn process_output(&self, id: &str) -> Result<ProcessLog> {
        if let Some(process) = self.inner.processes.get(id) {
            return Ok(process.log());
        }
        let info = self
            .inner
            .process_info(id)
            .ok_or_else(|| anyhow!("There's no process {id}"))?;
        let dir = self.inner.store.process_logs_dir(&info.thread_id);
        Ok(read_log(&logs_of(&dir, &info)))
    }

    /// Stop a running process and everything it started.
    pub async fn stop_process(&self, id: &str) -> Result<()> {
        self.inner.processes.stop(id).await.map_err(|e| anyhow!(e))
    }

    /// Type into a running background process's terminal.
    pub async fn write_process_input(&self, id: &str, text: &str) -> Result<()> {
        self.inner
            .processes
            .write_input(id, text)
            .await
            .map_err(|e| anyhow!(e))
    }

    /// Resize a running background process's terminal to its view's size.
    pub fn resize_process(&self, id: &str, cols: u16, rows: u16) -> Result<()> {
        self.inner
            .processes
            .resize(id, cols, rows)
            .map_err(|e| anyhow!(e))
    }

    /// Open a terminal for the user in a thread's folder: their own login
    /// shell, tracked with the thread's processes but hidden from its agents.
    /// On a shared host it's the opener's: the member a command runs for.
    pub fn open_terminal(&self, thread_id: &str) -> Result<ProcessInfo> {
        let thread = self.inner.thread_of(thread_id)?;
        let opened_by = ACTOR.try_with(Clone::clone).ok();
        let process = self
            .inner
            .process_scope(&thread, None)
            .open_terminal(opened_by)
            .map_err(|e| anyhow!("Couldn't start a shell: {e}"))?;
        Ok(process.info())
    }

    /// Share one of the user's terminals with its thread's agents, or stop.
    /// Shared, they can read it and, asking each time, type into it. The
    /// thread's agent hears about it at its next step; sharing and then
    /// stopping before that tells it nothing.
    pub fn share_terminal(&self, id: &str, shared: bool) -> Result<()> {
        let inner = &self.inner;
        let Some(terminal) = inner.processes.share(id, shared).map_err(|e| anyhow!(e))? else {
            return Ok(());
        };
        let thread = &terminal.thread_id;
        let event = AgentEvent::TerminalShared {
            process_id: id.to_owned(),
            shared,
        };
        inner.emitter.emit(thread, thread, event);
        let prefix = sharing_note_prefix(id);
        if !inner.notes.withdraw(&inner.emitter, thread, &prefix) {
            inner.leave_note(thread, sharing_note(id, shared));
        }
        Ok(())
    }
}

/// How the notes about sharing terminal `id` start, so an unread one can be
/// taken back.
fn sharing_note_prefix(id: &str) -> String {
    format!("[Muon] Terminal {id}: ")
}

/// What the thread's agent is told when the user shares a terminal or stops.
fn sharing_note(id: &str, shared: bool) -> String {
    let news = match shared {
        true => {
            "the user shared their own terminal with you. Read what it printed with \
             `process_output`, and type a line into it with `terminal_input`; they approve \
             each line. Leave it as they set it up."
        }
        false => "the user stopped sharing their terminal. You can't read it or type into it now.",
    };
    format!("{}{news}", sharing_note_prefix(id))
}

/// How long a lost process gets to exit after `SIGTERM` before `SIGKILL`.
const STOP_GRACE: Duration = Duration::from_secs(2);
/// How far a running process's start may be from the recorded one: `ps`
/// counts whole seconds, and the record is made just after the spawn.
const START_SLACK_SECS: u64 = 3;

/// Stop a process recorded by an earlier session, with everything it
/// started, if it's still running. Its pid may belong to an unrelated
/// process by now, so it's signalled only while that pid still leads its
/// own group, runs the recorded command and started when it was recorded.
async fn stop_if_still_ours(process: &ProcessInfo) {
    if !still_ours(process).await {
        return;
    }
    signal_group(process.pid, libc::SIGTERM);
    tokio::time::sleep(STOP_GRACE).await;
    if still_ours(process).await {
        signal_group(process.pid, libc::SIGKILL);
    }
}

async fn still_ours(process: &ProcessInfo) -> bool {
    let Some(pid) = process.pid else {
        return false;
    };
    let ps = tokio::process::Command::new("ps")
        .args(["-ww", "-o", "pgid=,etime=,command=", "-p", &pid.to_string()])
        .kill_on_drop(true)
        .output();
    let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(5), ps).await else {
        return false;
    };
    let listing = String::from_utf8_lossy(&output.stdout);
    is_same_process(&listing, process, now_ms() / 1000)
}

/// Whether `ps`'s `pgid etime command` line for the recorded pid describes
/// the recorded process, as of `now` (seconds since the epoch).
fn is_same_process(listing: &str, process: &ProcessInfo, now: u64) -> bool {
    let mut fields = listing.trim_start().splitn(3, char::is_whitespace);
    let (Some(group), Some(elapsed), Some(command)) = (fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    let leads_group = group.parse::<u32>().ok() == process.pid;
    let started_then = elapsed_secs(elapsed).is_some_and(|secs| {
        now.saturating_sub(secs).abs_diff(process.started_at / 1000) <= START_SLACK_SECS
    });
    let first_line = process.command.lines().next().unwrap_or_default().trim();
    leads_group && started_then && !first_line.is_empty() && command.contains(first_line)
}

/// `ps`'s elapsed time, `[[dd-]hh:]mm:ss`, in seconds.
fn elapsed_secs(etime: &str) -> Option<u64> {
    let (days, clock) = match etime.split_once('-') {
        Some((days, clock)) => (days.parse::<u64>().ok()?, clock),
        None => (0, etime),
    };
    let mut secs = 0;
    for part in clock.split(':') {
        secs = secs * 60 + part.parse::<u64>().ok()?;
    }
    Some(days * 86_400 + secs)
}

/// The latest record of every process in `events`.
fn latest_processes(events: &[Envelope]) -> HashMap<ProcessId, ProcessInfo> {
    events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::ProcessUpdated { process } => Some((process.id.clone(), process.clone())),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(pid: u32, command: &str, started_at: u64) -> ProcessInfo {
        ProcessInfo {
            id: "pr_1".into(),
            agent_id: "t".into(),
            thread_id: "t".into(),
            call_id: None,
            command: command.into(),
            cwd: "/".into(),
            background: true,
            terminal: false,
            shared: false,
            opened_by: None,
            foreground: None,
            pid: Some(pid),
            started_at,
            ended_at: None,
            status: ProcessStatus::Running,
            ports: Vec::new(),
        }
    }

    #[test]
    fn reads_ps_elapsed_times() {
        assert_eq!(elapsed_secs("00:07"), Some(7));
        assert_eq!(elapsed_secs("01:02:03"), Some(3723));
        assert_eq!(elapsed_secs("2-00:00:01"), Some(172_801));
        assert_eq!(elapsed_secs("x"), None);
    }

    #[test]
    fn only_the_recorded_process_matches() {
        let now = 1_000_000;
        let ours = record(42, "npm run dev\n--port 5173", (now - 65) * 1000);
        let line = "   42 01:05 /bin/zsh -c npm run dev\n";
        assert!(is_same_process(line, &ours, now));
        // The pid went to another program, or to the same command started later.
        assert!(!is_same_process(
            "42 01:05 /usr/bin/vim notes.txt",
            &ours,
            now
        ));
        assert!(!is_same_process(
            "42 00:05 /bin/zsh -c npm run dev",
            &ours,
            now
        ));
        // Not the group leader: signalling its group would hit something else.
        assert!(!is_same_process(
            "7 01:05 /bin/zsh -c npm run dev",
            &ours,
            now
        ));
        assert!(!is_same_process("", &ours, now));
    }

    #[tokio::test]
    async fn a_surviving_process_is_stopped_and_a_stranger_is_left_alone() {
        use std::os::unix::process::CommandExt;
        let spawn = |command: &str| {
            std::process::Command::new("/bin/sh")
                .args(["-c", command])
                .process_group(0)
                .spawn()
                .unwrap()
        };
        let mut survivor = spawn("sleep 30");
        let mut stranger = spawn("sleep 31");
        let started_at = now_ms();

        stop_if_still_ours(&record(survivor.id(), "sleep 30", started_at)).await;
        // Recorded with another command: its pid now belongs to something else.
        stop_if_still_ours(&record(stranger.id(), "sleep 99", started_at)).await;

        assert!(
            survivor.wait().unwrap().code().is_none(),
            "ended by a signal"
        );
        assert!(stranger.try_wait().unwrap().is_none(), "left running");
        stranger.kill().unwrap();
        let _ = stranger.wait();
    }
}
