//! Every shell command an agent runs, and every terminal the user opens,
//! tracked from start to exit.
//!
//! Each command runs in its own process group, read by a supervisor task.
//! Foreground commands, which a tool call waits for, have stdout and stderr on
//! one pipe and no input. Background commands and the user's own terminals run
//! on a pseudo-terminal (`pty`), so they keep their colors and progress bars
//! and the user can type into them from the view. Output goes to an in-memory
//! buffer (start and latest), the process's log file and, batched to at most
//! one send per 50 ms, to the observer that streams it to the UI. The bytes
//! stay raw for the view; agents read them as plain text (`plain`).
//! Foreground commands belong to a tool call; background ones keep running
//! until they exit, are stopped, their thread is deleted or archived, or Muon
//! quits.
//!
//! A background process counts as running until the shell has exited and
//! nothing it started still holds the output open. Its shell waits for the
//! jobs it started before exiting, so `server &` inside a background command
//! stays tracked. A foreground command whose leftovers hold the output after
//! the shell exits has them stopped (see `bash`).
//!
//! The user's terminals are theirs: agents neither see nor read them until
//! the user shares one (`Processes::share`), and never stop them. What runs
//! in a terminal's foreground is followed (`foreground`), so a shell idle at
//! its prompt can be told from one running a command.

mod buffer;
mod foreground;
mod log;
mod plain;
mod ports;
mod pty;
mod shell;

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::net::unix::pipe;
use tokio::process::{Child, Command};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use self::buffer::OutputBuffer;
pub use self::buffer::Retained;
use self::log::LogWriter;
pub use self::log::{read as read_log, read_at as read_log_at};
pub use self::plain::plain;
use self::ports::PortScanner;
use self::pty::Pty;
use crate::protocol::{
    AgentId, MemberId, ProcessId, ProcessInfo, ProcessLog, ProcessStatus, now_ms,
};

/// Output is sent on at most this often; what arrives meanwhile waits to go
/// with it. The first output after a quiet spell goes at once, so what's
/// typed into a terminal echoes without delay.
const FLUSH_EVERY: Duration = Duration::from_millis(50);
/// Output waiting to be sent that's flushed right away.
const MAX_PENDING: usize = 64 * 1024;
/// How long to keep reading after the shell exits, for output still in flight.
const PIPE_GRACE: Duration = Duration::from_secs(1);
/// How long a stopped process gets to exit after SIGTERM before SIGKILL.
const STOP_GRACE: Duration = Duration::from_secs(2);
/// How long quitting Muon waits for processes to exit after SIGTERM.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);
/// Finished processes whose output stays in memory; older ones read their log.
const KEPT_FINISHED: usize = 64;
/// What programs on a terminal are told about it.
const TERMINAL_ENV: [(&str, &str); 2] = [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")];
/// An agent's background command has no one paging through output, and a
/// pager would wait for keys forever.
const NO_PAGER_ENV: [(&str, &str); 2] = [("PAGER", "cat"), ("GIT_PAGER", "cat")];

/// How a process runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// An agent's command that its call waits for: output on a pipe, no input.
    Foreground,
    /// An agent's command that keeps running, on a terminal.
    Background,
    /// The user's own interactive shell, on a terminal. Agents don't see it
    /// unless the user shares it.
    Terminal,
}

/// Hears about processes as they change. Called from the supervisor tasks
/// (and from `shutdown`); keep it quick.
pub trait ProcessObserver: Send + Sync {
    /// Started, found a port, or ended: the whole record.
    fn changed(&self, _process: &ProcessInfo) {}
    /// New output, `offset..end` in bytes.
    fn output(&self, _process: &ProcessInfo, _offset: u64, _end: u64, _text: String) {}
}

/// No one listening, e.g. in tool tests.
impl ProcessObserver for () {}

/// Whose a command is.
#[derive(Debug, Clone)]
pub struct Owner {
    pub agent: AgentId,
    pub thread: AgentId,
    /// The tool call that ran it, if any.
    pub call: Option<String>,
}

/// How an agent's commands run and whose they are: everything a launch
/// needs but the command itself.
#[derive(Clone)]
pub struct Scope {
    pub processes: Processes,
    pub owner: Owner,
    pub cwd: PathBuf,
    pub env: Vec<(String, OsString)>,
    /// Where log files go (the thread's `processes` folder).
    pub log_dir: PathBuf,
}

impl Scope {
    /// Start `command` in a shell. Must be called inside a Tokio runtime.
    pub fn start(&self, command: &str, background: bool) -> std::io::Result<ProcessHandle> {
        let (kind, line) = if background {
            (Kind::Background, outliving_its_jobs(command))
        } else {
            (Kind::Foreground, command.to_owned())
        };
        let shell = shell::Shell::for_commands().command(&line);
        self.processes.start(self, shell, command, kind, None)
    }

    /// Open a terminal for the user: their own login shell, in this scope's
    /// folder. It runs until they exit it or it's stopped like any other.
    /// `opened_by` is the member who opened it on a shared host, `None` for
    /// the host's own user.
    pub fn open_terminal(&self, opened_by: Option<MemberId>) -> std::io::Result<ProcessHandle> {
        let (shell, program) = shell::login_shell();
        self.processes
            .start(self, shell, &program, Kind::Terminal, opened_by)
    }

    /// One of this thread's processes its agents may see, while its output
    /// is still in memory.
    pub fn get(&self, id: &str) -> Option<ProcessHandle> {
        self.processes.get(id).filter(|p| {
            let info = &p.entry.state().info;
            info.thread_id == self.owner.thread && seen_by_agents(info)
        })
    }

    /// One of this thread's terminals that the user shared, while it runs.
    pub fn shared_terminal(&self, id: &str) -> Option<ProcessHandle> {
        self.get(id).filter(|p| {
            let info = p.info();
            info.terminal && info.status == ProcessStatus::Running
        })
    }

    /// This thread's running processes its agents may see, oldest first.
    pub fn running(&self) -> Vec<ProcessInfo> {
        let mut running = self.processes.running(&self.owner.thread);
        running.retain(seen_by_agents);
        running
    }
}

/// Agents see their thread's processes, but none of the user's terminals
/// that the user hasn't shared.
fn seen_by_agents(info: &ProcessInfo) -> bool {
    !info.terminal || info.shared
}

/// Where a process's log goes in a thread's `processes` folder. The user's
/// terminals log apart, so an agent's read of an ended process's log (which
/// goes by id) never finds one.
pub fn logs_of(dir: &std::path::Path, info: &ProcessInfo) -> PathBuf {
    let dir = match info.terminal {
        true => dir.join("terminals"),
        false => dir.to_path_buf(),
    };
    log_path(&dir, &info.id)
}

#[derive(Clone)]
pub struct Processes {
    shared: Arc<Shared>,
}

struct Shared {
    entries: Mutex<HashMap<ProcessId, Arc<Entry>>>,
    observer: Arc<dyn ProcessObserver>,
}

struct Entry {
    id: ProcessId,
    /// The shell's pid, which leads the process group.
    pid: Option<u32>,
    /// Started in the background, or moved there after a timeout.
    background: AtomicBool,
    state: Mutex<State>,
    /// Cancelled when someone asks it to stop.
    stopping: CancellationToken,
    /// Cancelled once it has ended and its output is all in.
    done: CancellationToken,
    /// The terminal it runs on, which takes its input; foreground commands have none.
    pty: Option<Arc<Pty>>,
}

struct State {
    info: ProcessInfo,
    output: OutputBuffer,
    /// Read but not yet flushed.
    pending: Vec<u8>,
    log: LogWriter,
    ports: PortScanner,
    /// Why it was stopped, which wins over its exit code.
    stopped_as: Option<ProcessStatus>,
    /// Where the agent's `process_output` left off.
    read_cursor: u64,
    /// The shell exited but something it started still held the output.
    pipes_held: bool,
}

impl Processes {
    pub fn new(observer: Arc<dyn ProcessObserver>) -> Self {
        Self {
            shared: Arc::new(Shared {
                entries: Mutex::new(HashMap::new()),
                observer,
            }),
        }
    }

    /// Start `command`, shown as `command_line`; a terminal `opened_by` a member.
    fn start(
        &self,
        scope: &Scope,
        mut command: Command,
        command_line: &str,
        kind: Kind,
        opened_by: Option<MemberId>,
    ) -> std::io::Result<ProcessHandle> {
        crate::child_env::scrub(command.as_std_mut());
        command
            .current_dir(&scope.cwd)
            .envs(scope.env.iter().map(|(k, v)| (k, v)))
            .kill_on_drop(true);
        let (child, output, pty) = match kind {
            Kind::Foreground => {
                let (child, pipe) = spawn_on_pipe(command)?;
                (child, Output::Pipe(pipe), None)
            }
            Kind::Background | Kind::Terminal => {
                command.envs(TERMINAL_ENV);
                if kind == Kind::Background {
                    command.envs(NO_PAGER_ENV);
                }
                let (child, pty) = spawn_on_pty(command)?;
                (child, Output::Pty(pty.clone()), Some(pty))
            }
        };

        let id = format!("pr_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let info = ProcessInfo {
            id: id.clone(),
            agent_id: scope.owner.agent.clone(),
            thread_id: scope.owner.thread.clone(),
            call_id: scope.owner.call.clone(),
            command: command_line.to_owned(),
            cwd: scope.cwd.to_string_lossy().into_owned(),
            background: kind != Kind::Foreground,
            terminal: kind == Kind::Terminal,
            shared: false,
            opened_by,
            foreground: None,
            pid: child.id(),
            started_at: now_ms(),
            ended_at: None,
            status: ProcessStatus::Running,
            ports: Vec::new(),
        };
        let entry = Arc::new(Entry {
            id: id.clone(),
            pid: child.id(),
            background: AtomicBool::new(kind != Kind::Foreground),
            state: Mutex::new(State {
                log: LogWriter::new(logs_of(&scope.log_dir, &info)),
                info: info.clone(),
                output: OutputBuffer::default(),
                pending: Vec::new(),
                ports: PortScanner::default(),
                stopped_as: None,
                read_cursor: 0,
                pipes_held: false,
            }),
            stopping: CancellationToken::new(),
            done: CancellationToken::new(),
            pty,
        });
        self.shared
            .entries
            .lock()
            .expect("processes lock")
            .insert(id, entry.clone());
        self.shared.observer.changed(&info);
        tokio::spawn(supervise(self.shared.clone(), entry.clone(), child, output));
        if kind == Kind::Terminal {
            tokio::spawn(foreground::follow(self.shared.clone(), entry.clone()));
        }
        Ok(ProcessHandle {
            entry,
            shared: self.shared.clone(),
        })
    }

    /// A process started in this session, while its output is still in memory.
    pub fn get(&self, id: &str) -> Option<ProcessHandle> {
        let shared = self.shared.clone();
        self.shared
            .entry(id)
            .map(|entry| ProcessHandle { entry, shared })
    }

    /// A thread's running processes, oldest first.
    pub fn running(&self, thread: &str) -> Vec<ProcessInfo> {
        let mut running: Vec<ProcessInfo> = self
            .shared
            .entries()
            .into_iter()
            .map(|e| e.state().info.clone())
            .filter(|i| i.thread_id == thread && i.status == ProcessStatus::Running)
            .collect();
        running.sort_by_key(|i| i.started_at);
        running
    }

    /// Stop a running process: SIGTERM to its group, SIGKILL if it's still
    /// there after a moment. Returns once it has ended.
    pub async fn stop(&self, id: &str) -> Result<(), String> {
        let entry = self
            .shared
            .entry(id)
            .ok_or_else(|| format!("There's no running process {id}."))?;
        if entry.done.is_cancelled() {
            return Err(format!("Process {id} has already ended."));
        }
        entry.stop(ProcessStatus::Killed, libc::SIGTERM);
        let deadline = tokio::time::Instant::now() + STOP_GRACE;
        let _ = tokio::time::timeout_at(deadline, entry.done.cancelled()).await;
        // The shell may have gone while a job it started ignores SIGTERM: the
        // rest of its group gets what's left of the grace, then SIGKILL too.
        while group_alive(entry.pid) && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        if group_alive(entry.pid) || !entry.done.is_cancelled() {
            signal_group(entry.pid, libc::SIGKILL);
            let _ = tokio::time::timeout(PIPE_GRACE * 2, entry.done.cancelled()).await;
        }
        Ok(())
    }

    /// Stop every running process of a thread; returns once they've ended.
    pub async fn stop_thread(&self, thread: &str) {
        let running = self.running(thread);
        let stops = running.iter().map(|info| self.stop(&info.id));
        futures::future::join_all(stops).await;
    }

    /// Share one of the user's running terminals with its thread's agents, or
    /// stop. The record as it is now, or `None` when that changes nothing.
    pub fn share(&self, id: &str, shared: bool) -> Result<Option<ProcessInfo>, String> {
        let entry = self
            .shared
            .entry(id)
            .ok_or_else(|| format!("There's no terminal {id}."))?;
        let info = {
            let mut state = entry.state();
            if !state.info.terminal {
                return Err("Only the user's own terminals can be shared.".into());
            }
            if state.info.status != ProcessStatus::Running {
                return Err("That terminal has ended.".into());
            }
            if state.info.shared == shared {
                return Ok(None);
            }
            state.info.shared = shared;
            state.info.clone()
        };
        self.shared.observer.changed(&info);
        Ok(Some(info))
    }

    /// Type `text` into a running process's terminal: keys as a terminal
    /// sends them, so `\x03` is Ctrl-C and `\x04` ends the input.
    pub async fn write_input(&self, id: &str, text: &str) -> Result<(), String> {
        let pty = self.terminal(id)?;
        pty.write_all(text.as_bytes())
            .await
            .map_err(|e| format!("Couldn't write to the process: {e}"))
    }

    /// Resize a running process's terminal to follow its view.
    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let pty = self.terminal(id)?;
        pty.resize(pty::Size { cols, rows })
            .map_err(|e| format!("Couldn't resize the terminal: {e}"))
    }

    fn terminal(&self, id: &str) -> Result<Arc<Pty>, String> {
        let entry = self
            .shared
            .entry(id)
            .filter(|e| !e.done.is_cancelled())
            .ok_or_else(|| format!("Process {id} isn't running."))?;
        entry
            .pty
            .clone()
            .ok_or_else(|| "Only background processes take input.".to_owned())
    }

    /// Stop everything, for quitting Muon: SIGTERM, a short wait, then
    /// SIGKILL. Each process is reported as killed before this returns, so
    /// the record reaches the log before it's flushed.
    pub fn shutdown(&self) {
        let running: Vec<Arc<Entry>> = self
            .shared
            .entries()
            .into_iter()
            .filter(|e| !e.done.is_cancelled())
            .collect();
        for entry in &running {
            entry.stop(ProcessStatus::Killed, libc::SIGTERM);
        }
        let deadline = std::time::Instant::now() + SHUTDOWN_GRACE;
        while running.iter().any(|e| group_alive(e.pid)) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        for entry in &running {
            signal_group(entry.pid, libc::SIGKILL);
            self.shared.finish(entry, None);
        }
    }
}

/// A process this session started.
pub struct ProcessHandle {
    entry: Arc<Entry>,
    shared: Arc<Shared>,
}

impl ProcessHandle {
    pub fn id(&self) -> &str {
        &self.entry.id
    }

    pub fn info(&self) -> ProcessInfo {
        self.entry.state().info.clone()
    }

    /// Wait until it has ended, its output is all in and its end is reported.
    pub async fn finished(&self) {
        self.entry.done.cancelled().await;
    }

    /// Stop it right away (SIGKILL), recording why.
    pub fn kill(&self, reason: ProcessStatus) {
        self.entry.stop(reason, libc::SIGKILL);
    }

    /// Something a foreground command left running held its output open and was stopped.
    pub fn pipes_held(&self) -> bool {
        self.entry.state().pipes_held
    }

    /// Its output from `from` on.
    pub fn output_from(&self, from: u64) -> Retained {
        self.entry.state().output.retained_from(from)
    }

    /// For the agent: output since `since`, or since its last read, at most
    /// `max` bytes (the latest). Returns the output and its end offset.
    pub fn read_new(&self, since: Option<u64>, max: usize) -> (Retained, u64) {
        let mut state = self.entry.state();
        let from = since.unwrap_or(state.read_cursor);
        let end = state.output.end();
        state.read_cursor = end;
        (state.output.retained_from(from).latest(max), end)
    }

    /// For the agent: at most `max` bytes from offset `from` on, read
    /// forward, from memory or, for the middle memory dropped, from its
    /// log. Returns the bytes and the output's end offset.
    pub fn read_forward(&self, from: u64, max: usize) -> (Vec<u8>, u64) {
        let (retained, end, log) = {
            let state = self.entry.state();
            let retained = state.output.retained_from(from);
            (retained, state.output.end(), state.log.path().to_owned())
        };
        let mut bytes = retained.head;
        if retained.omitted == 0 {
            bytes.extend(retained.tail);
        } else if bytes.len() < max {
            bytes = log::read_at(&log, from, max);
        }
        bytes.truncate(max);
        (bytes, end)
    }

    /// A foreground command that ran past its time limit keeps running in
    /// the background instead of being stopped: it stops being tied to its
    /// call, and the agent's reads start after what it has seen. Returns
    /// where they start.
    pub fn move_to_background(&self) -> u64 {
        self.entry.background.store(true, Ordering::Relaxed);
        let (info, from) = {
            let mut state = self.entry.state();
            state.info.background = true;
            state.read_cursor = state.output.end();
            (state.info.clone(), state.read_cursor)
        };
        self.shared.observer.changed(&info);
        from
    }

    /// Everything kept, for opening its view.
    pub fn log(&self) -> ProcessLog {
        let state = self.entry.state();
        let retained = state.output.retained_from(0);
        ProcessLog {
            head: String::from_utf8_lossy(&retained.head).into_owned(),
            tail: String::from_utf8_lossy(&retained.tail).into_owned(),
            omitted: retained.omitted,
            end: state.output.end(),
        }
    }
}

impl Shared {
    fn entry(&self, id: &str) -> Option<Arc<Entry>> {
        self.entries
            .lock()
            .expect("processes lock")
            .get(id)
            .cloned()
    }

    fn entries(&self) -> Vec<Arc<Entry>> {
        let entries = self.entries.lock().expect("processes lock");
        entries.values().cloned().collect()
    }

    /// Move pending output into the buffer and log, and send it on. Unless
    /// `all`, an unfinished UTF-8 character waits for the rest of it.
    fn flush(&self, entry: &Entry, all: bool) {
        let mut state = entry.state();
        let complete = if all {
            state.pending.len()
        } else {
            complete_utf8_len(&state.pending)
        };
        if complete == 0 {
            return;
        }
        let bytes: Vec<u8> = state.pending.drain(..complete).collect();
        let offset = state.output.end();
        state.output.push(&bytes);
        state.log.write(&bytes);
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let new_ports = state.ports.scan(&text);
        state.info.ports.extend(&new_ports);
        let (info, end) = (state.info.clone(), state.output.end());
        drop(state);
        self.observer.output(&info, offset, end, text);
        if !new_ports.is_empty() {
            self.observer.changed(&info);
        }
    }

    /// Record how it ended, once, and drop the oldest finished processes
    /// from memory.
    fn finish(&self, entry: &Entry, code: Option<i32>) {
        let info = {
            let mut state = entry.state();
            if state.info.status != ProcessStatus::Running {
                return;
            }
            state.info.status = match (state.stopped_as, code) {
                (Some(reason), _) => reason,
                (None, Some(code)) => ProcessStatus::Exited { code },
                (None, None) => ProcessStatus::Killed,
            };
            state.info.ended_at = Some(now_ms());
            state.info.foreground = None;
            state.info.clone()
        };
        // Reported before anyone waiting hears it ended: deleting a thread
        // waits for its processes, then removes the folder this writes to.
        self.observer.changed(&info);
        entry.done.cancel();
        self.forget_old();
    }

    fn forget_old(&self) {
        let mut entries = self.entries.lock().expect("processes lock");
        let mut finished: Vec<(u64, ProcessId)> = entries
            .values()
            .filter_map(|e| e.state().info.ended_at.map(|at| (at, e.id.clone())))
            .collect();
        if finished.len() <= KEPT_FINISHED {
            return;
        }
        finished.sort();
        for (_, id) in &finished[..finished.len() - KEPT_FINISHED] {
            entries.remove(id);
        }
    }
}

impl Entry {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("process state lock")
    }

    fn stop(&self, reason: ProcessStatus, signal: libc::c_int) {
        self.state().stopped_as.get_or_insert(reason);
        self.stopping.cancel();
        signal_group(self.pid, signal);
    }
}

/// Spawn `command` with stdout and stderr on one pipe and no input.
fn spawn_on_pipe(mut command: Command) -> std::io::Result<(Child, pipe::Receiver)> {
    let (reader, writer) = std::io::pipe()?;
    command
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        // Its own group, so stopping it reaches everything it started.
        .process_group(0);
    let child = command.spawn()?;
    // The command keeps our copies of the pipe's write end; without
    // dropping them the pipe would never report the end of output.
    drop(command);
    Ok((child, pipe::Receiver::from_owned_fd(OwnedFd::from(reader))?))
}

/// A background command's line, run so its shell waits for the jobs it
/// started: the shell leads the terminal's session, which ends when it
/// exits, and `server &` would lose its output and its tracking with it.
/// The command's own exit status is kept.
fn outliving_its_jobs(line: &str) -> String {
    format!("{line}\n__muon_status=$?; wait; exit $__muon_status")
}

/// Spawn `command` on a new terminal, leading its own session (and so its
/// own group).
fn spawn_on_pty(mut command: Command) -> std::io::Result<(Child, Arc<Pty>)> {
    let (pty, terminal) = pty::open(pty::INITIAL_SIZE)?;
    terminal.attach(&mut command)?;
    let child = command.spawn()?;
    // As with a pipe: our copies of the terminal would keep it open forever.
    drop(command);
    drop(terminal);
    Ok((child, Arc::new(pty)))
}

/// Where a process's output comes from.
enum Output {
    Pipe(pipe::Receiver),
    Pty(Arc<Pty>),
}

impl Output {
    async fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Output::Pipe(pipe) => pipe.read(buf).await,
            Output::Pty(pty) => pty.read(buf).await,
        }
    }
}

/// Read the output until the process has exited and its output is closed,
/// sending it on in batches, then record how it ended.
async fn supervise(shared: Arc<Shared>, entry: Arc<Entry>, mut child: Child, mut output: Output) {
    let mut chunk = vec![0u8; 16 * 1024];
    let mut output_closed = false;
    let mut exit: Option<Option<i32>> = None;
    let mut flush_at: Option<Instant> = None;
    let mut flushed_at: Option<Instant> = None;
    // Once set, how long leftovers may keep the output open.
    let mut give_up_at: Option<Instant> = None;
    while !(output_closed && exit.is_some()) {
        tokio::select! {
            read = output.read(&mut chunk), if !output_closed => match read {
                Ok(0) | Err(_) => output_closed = true,
                Ok(n) => {
                    let pending = {
                        let mut state = entry.state();
                        state.pending.extend_from_slice(&chunk[..n]);
                        state.pending.len()
                    };
                    if pending >= MAX_PENDING {
                        shared.flush(&entry, false);
                        (flush_at, flushed_at) = (None, Some(Instant::now()));
                    } else {
                        let next = flushed_at.map_or_else(Instant::now, |at| at + FLUSH_EVERY);
                        flush_at.get_or_insert(next);
                    }
                }
            },
            status = child.wait(), if exit.is_none() => {
                exit = Some(status.ok().and_then(|s| s.code()));
                if !entry.background.load(Ordering::Relaxed) || entry.stopping.is_cancelled() {
                    give_up_at = Some(Instant::now() + PIPE_GRACE);
                }
            },
            // A background shell already gone, with leftovers asked to stop.
            () = entry.stopping.cancelled(), if exit.is_some() && give_up_at.is_none() => {
                give_up_at = Some(Instant::now() + PIPE_GRACE);
            },
            () = sleep_until(flush_at), if flush_at.is_some() => {
                shared.flush(&entry, false);
                (flush_at, flushed_at) = (None, Some(Instant::now()));
            },
            () = sleep_until(give_up_at), if give_up_at.is_some() => {
                entry.state().pipes_held = true;
                signal_group(entry.pid, libc::SIGKILL);
                break;
            },
        }
    }
    shared.flush(&entry, true);
    shared.finish(&entry, exit.flatten());
}

async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// The length of `bytes` without an unfinished UTF-8 character at the end.
fn complete_utf8_len(bytes: &[u8]) -> usize {
    for back in 1..=bytes.len().min(4) {
        let start = bytes.len() - back;
        let byte = bytes[start];
        if byte & 0xC0 == 0x80 {
            continue; // A continuation byte: keep looking for the character's start.
        }
        let width = match byte {
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => 1,
        };
        return if back < width { start } else { bytes.len() };
    }
    bytes.len()
}

/// Where a process's log goes. Ids come from agents too, so anything but
/// the characters of our own ids is refused.
pub fn log_path(dir: &std::path::Path, id: &str) -> PathBuf {
    let safe: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    dir.join(format!("{safe}.log"))
}

/// Signal a process group. Never group 0 or 1: killpg(0) would signal Muon's own group.
pub fn signal_group(pid: Option<u32>, signal: libc::c_int) {
    let Some(group) = valid_group(pid) else {
        return;
    };
    // SAFETY: killpg only sends a signal; it has no memory-safety preconditions.
    unsafe { libc::killpg(group, signal) };
}

fn group_alive(pid: Option<u32>) -> bool {
    // SAFETY: signal 0 only checks that the group still has members.
    valid_group(pid).is_some_and(|group| unsafe { libc::killpg(group, 0) } == 0)
}

fn valid_group(pid: Option<u32>) -> Option<libc::pid_t> {
    pid.and_then(|p| libc::pid_t::try_from(p).ok())
        .filter(|p| *p > 1)
}

#[cfg(test)]
mod tests;
