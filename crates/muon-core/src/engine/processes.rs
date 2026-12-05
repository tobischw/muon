//! The engine's side of process tracking: reporting process changes as
//! persisted agent events and their output as transient engine events, the
//! commands the UI calls, and marking processes Muon lost when it last quit.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Result, anyhow};

use super::agent::Agent;
use super::emitter::Emitter;
use super::{Engine, Inner};
use crate::processes::{Owner, ProcessObserver, Scope, log_path, read_log};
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
    /// killed: quitting stops them all.
    pub(super) fn mark_lost_processes(&self) {
        let lost: Vec<ProcessInfo> = self.emitter.read(|events| {
            latest_processes(events)
                .into_values()
                .filter(|p| p.status == ProcessStatus::Running)
                .collect()
        });
        for mut process in lost {
            process.status = ProcessStatus::Killed;
            process.ended_at = Some(now_ms());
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
        Ok(read_log(&log_path(&dir, id)))
    }

    /// Stop a running process and everything it started.
    pub async fn stop_process(&self, id: &str) -> Result<()> {
        self.inner.processes.stop(id).await.map_err(|e| anyhow!(e))
    }

    /// Send text to a running background process's stdin.
    pub async fn write_process_input(&self, id: &str, text: &str) -> Result<()> {
        self.inner
            .processes
            .write_input(id, text)
            .await
            .map_err(|e| anyhow!(e))
    }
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
