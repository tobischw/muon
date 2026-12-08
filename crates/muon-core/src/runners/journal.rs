//! A served engine's stream on disk (`stream.jsonl`): every envelope it
//! delivers, and a shared host's project items, in order, numbered 1, 2,
//! 3, … across restarts. Unlike the engine's own history it keeps every
//! delta and every `deleted`, so a client can resume from any position with
//! no gaps and no repeats (docs/remote-runners.md §6, protocol §3.6).
//!
//! Each subscriber sees the stream through its own filter: a shared host's
//! member gets only their projects' frames (protocol §3.6).
//!
//! A shared project's sidebar folders and recurring schedules are project
//! items too. The engine announces a change only as live news, which a
//! member who's away would miss, so the journal records the whole list for
//! the projects its host shares ([`Journal::keep_folders_of`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use super::wire::Frame;
use crate::engine::EventSink;
use crate::protocol::{
    AgentEvent, AgentId, EngineEvent, Envelope, MemberId, ProcessId, ProjectEnvelope, ProjectEvent,
    ProjectId, RecurringSchedule, ThreadFolder, now_ms,
};

/// Live frames a slow client may fall behind by before it's dropped (it
/// then resumes from its cursor).
const LIVE_BACKLOG: usize = 4096;

/// Which frames a subscriber gets.
pub type Filter = Box<dyn Fn(&Frame) -> bool + Send + Sync>;

/// Whether a project is shared, so its folders are kept as project items.
type Shares = Box<dyn Fn(&str) -> bool + Send + Sync>;

pub struct Journal {
    path: PathBuf,
    /// The first position of this run of the stream: 1, unless the stream
    /// was begun again ([`Journal::begin`]).
    start: u64,
    state: Mutex<State>,
    live: broadcast::Sender<Frame>,
    /// Set by the Chamber host: the projects whose folders are recorded.
    keeps_folders: OnceLock<Shares>,
}

struct State {
    log: BufWriter<File>,
    last: u64,
    learned: Learned,
}

/// What the recorded frames say, for lookups.
#[derive(Default)]
struct Learned {
    /// The project of every agent the stream has spawned, kept after the
    /// engine forgets deleted ones, so their last frames still find their
    /// subscribers.
    projects: HashMap<AgentId, ProjectId>,
    /// Each project's folders as last recorded, so a list is never recorded twice.
    folders: HashMap<ProjectId, Vec<ThreadFolder>>,
    /// The same for its recurring schedules.
    recurring: HashMap<ProjectId, Vec<RecurringSchedule>>,
    /// Who opened each terminal (`None`: the host's own user), so a
    /// member's filter keeps other people's from them, output included.
    terminals: HashMap<ProcessId, Option<MemberId>>,
}

/// The line [`Journal::begin`] leaves where the previous run ended.
#[derive(Serialize, Deserialize)]
struct Restart {
    restart: u64,
}

impl Journal {
    /// Open the stream at `path`, continuing it.
    pub fn open(path: PathBuf) -> Result<Self> {
        let frames = read(&path, 0)?;
        let last = last_position(&path, &frames)?;
        Self::with(path, 1, last, &frames)
    }

    /// Begin the stream at `path` again, numbered after where it ended. For
    /// a desktop, whose engine numbers its events afresh at each launch and
    /// so can't be continued: its history is written again by whoever
    /// feeds the journal, and clients whose cursor is from before start
    /// over ([`Journal::is_stale`]). Project items have no other record, so
    /// they're carried over, renumbered, ahead of everything else; of each
    /// project's folders, only the latest.
    pub fn begin(path: PathBuf) -> Result<Self> {
        let frames = read(&path, 0)?;
        let last = last_position(&path, &frames)?;
        let mut file = File::create(&path)?;
        serde_json::to_writer(&mut file, &Restart { restart: last })?;
        file.write_all(b"\n")?;
        drop(file);
        let journal = Self::with(path, last + 1, last, &[])?;
        for envelope in worth_carrying(frames) {
            journal.carry(envelope)?;
        }
        Ok(journal)
    }

    /// Write a project item from an earlier run at the next position.
    fn carry(&self, mut envelope: ProjectEnvelope) -> Result<()> {
        let mut state = self.state.lock().expect("journal lock");
        let n = state.last + 1;
        envelope.seq = n;
        write(&mut state, &Frame::Project { n, envelope }, true)
    }

    fn with(path: PathBuf, start: u64, last: u64, frames: &[Frame]) -> Result<Self> {
        let log = BufWriter::new(OpenOptions::new().create(true).append(true).open(&path)?);
        let mut learned = Learned::default();
        for frame in frames {
            learned.learn(frame);
        }
        Ok(Self {
            path,
            start,
            state: Mutex::new(State { log, last, learned }),
            live: broadcast::channel(LIVE_BACKLOG).0,
            keeps_folders: OnceLock::new(),
        })
    }

    /// The last position written.
    pub fn end(&self) -> u64 {
        self.state.lock().expect("journal lock").last
    }

    /// Whether a client at `after` can't resume here and must start over
    /// from 0: its cursor is beyond the end (the data was reset), or from
    /// an earlier run of a stream that was begun again.
    pub fn is_stale(&self, after: u64) -> bool {
        after > self.end() || (after > 0 && after < self.start)
    }

    /// The project agent `agent` works in, as the stream recorded it.
    pub fn project_of(&self, agent: &str) -> Option<ProjectId> {
        let state = self.state.lock().expect("journal lock");
        state.learned.projects.get(agent).cloned()
    }

    /// Whether `process` is a terminal someone other than `member` opened,
    /// which nobody but its opener hears of (protocol §4.4).
    pub fn is_terminal_of_another(&self, process: &str, member: &MemberId) -> bool {
        let state = self.state.lock().expect("journal lock");
        state
            .learned
            .terminals
            .get(process)
            .is_some_and(|opener| opener.as_ref() != Some(member))
    }

    /// Record the folders of the projects `shares` says are shared, as the
    /// engine announces them. Set once, by the Chamber host.
    pub fn keep_folders_of(&self, shares: impl Fn(&str) -> bool + Send + Sync + 'static) {
        if self.keeps_folders.set(Box::new(shares)).is_err() {
            tracing::error!("the journal already keeps a host's folders");
        }
    }

    /// Record `project`'s folders as a project item, unless they're what
    /// was recorded last (none, for a project never recorded).
    pub fn record_folders(&self, project: &str, folders: Vec<ThreadFolder>) -> Result<()> {
        let mut state = self.state.lock().expect("journal lock");
        let last = state.learned.folders.get(project).map(Vec::as_slice);
        if last.unwrap_or_default() == folders.as_slice() {
            return Ok(());
        }
        let event = ProjectEvent::FoldersChanged { folders };
        self.record_in(&mut state, project, None, event)?;
        Ok(())
    }

    /// Record `project`'s recurring schedules as a project item, unless
    /// they're what was recorded last (none, for a project never recorded).
    pub fn record_recurring(&self, project: &str, schedules: Vec<RecurringSchedule>) -> Result<()> {
        let mut state = self.state.lock().expect("journal lock");
        let last = state.learned.recurring.get(project).map(Vec::as_slice);
        if last.unwrap_or_default() == schedules.as_slice() {
            return Ok(());
        }
        let event = ProjectEvent::RecurringSchedulesChanged { schedules };
        self.record_in(&mut state, project, None, event)?;
        Ok(())
    }

    /// What was recorded after `after`, then live frames, through `filter`.
    pub fn subscribe(&self, after: u64, filter: Filter) -> Result<Feed> {
        let live = {
            let mut state = self.state.lock().expect("journal lock");
            state.log.flush()?;
            self.live.subscribe()
        };
        // Frames written after the receiver was made are also in the file;
        // the feed skips live ones at or below what it already sent.
        let recorded = read(&self.path, after)?.into();
        Ok(Feed {
            recorded,
            live,
            sent: after,
            filter,
        })
    }

    /// Record a shared project's item, numbered with everything else.
    pub fn record_project(
        &self,
        project: &str,
        by: Option<MemberId>,
        event: ProjectEvent,
    ) -> Result<ProjectEnvelope> {
        let mut state = self.state.lock().expect("journal lock");
        self.record_in(&mut state, project, by, event)
    }

    fn record_in(
        &self,
        state: &mut State,
        project: &str,
        by: Option<MemberId>,
        event: ProjectEvent,
    ) -> Result<ProjectEnvelope> {
        let n = state.last + 1;
        let envelope = ProjectEnvelope {
            seq: n,
            project_id: project.to_owned(),
            at: now_ms(),
            by,
            event,
        };
        let frame = Frame::Project {
            n,
            envelope: envelope.clone(),
        };
        write(state, &frame, true)?;
        let _ = self.live.send(frame);
        Ok(envelope)
    }

    /// Hand a live-only frame to every subscriber.
    pub fn broadcast(&self, event: EngineEvent) {
        // No receivers is fine: nobody is connected.
        let _ = self.live.send(Frame::Engine { event });
    }

    fn append(&self, envelope: &Envelope) -> Result<()> {
        let mut state = self.state.lock().expect("journal lock");
        let frame = Frame::Event {
            n: state.last + 1,
            envelope: envelope.clone(),
        };
        let delta = matches!(
            envelope.event,
            AgentEvent::TextDelta { .. } | AgentEvent::ThinkingDelta { .. }
        );
        write(&mut state, &frame, !delta)?;
        let _ = self.live.send(frame);
        Ok(())
    }
}

/// Write `frame` as the next position, and learn what it says about agents.
fn write(state: &mut State, frame: &Frame, flush: bool) -> Result<()> {
    serde_json::to_writer(&mut state.log, frame)?;
    state.log.write_all(b"\n")?;
    if flush {
        state.log.flush()?;
    }
    state.last += 1;
    state.learned.learn(frame);
    Ok(())
}

impl Learned {
    fn learn(&mut self, frame: &Frame) {
        match frame {
            Frame::Event { envelope, .. } => match &envelope.event {
                AgentEvent::Spawned { agent } => {
                    self.projects
                        .insert(agent.id.clone(), agent.project_id.clone());
                }
                AgentEvent::ProcessUpdated { process } if process.terminal => {
                    self.terminals
                        .insert(process.id.clone(), process.opened_by.clone());
                }
                _ => {}
            },
            Frame::Project { envelope, .. } => match &envelope.event {
                ProjectEvent::FoldersChanged { folders } => {
                    self.folders
                        .insert(envelope.project_id.clone(), folders.clone());
                }
                ProjectEvent::RecurringSchedulesChanged { schedules } => {
                    self.recurring
                        .insert(envelope.project_id.clone(), schedules.clone());
                }
                _ => {}
            },
            Frame::Engine { .. } => {}
        }
    }
}

/// The project items among `frames`, but of each project's folders and
/// recurring schedules only the latest, which replaces the ones before.
fn worth_carrying(frames: Vec<Frame>) -> Vec<ProjectEnvelope> {
    let mut folders_seen = HashSet::new();
    let mut recurring_seen = HashSet::new();
    let mut kept: Vec<ProjectEnvelope> = frames
        .into_iter()
        .rev()
        .filter_map(|frame| match frame {
            Frame::Project { envelope, .. } => Some(envelope),
            _ => None,
        })
        .filter(|envelope| match envelope.event {
            ProjectEvent::FoldersChanged { .. } => folders_seen.insert(envelope.project_id.clone()),
            ProjectEvent::RecurringSchedulesChanged { .. } => {
                recurring_seen.insert(envelope.project_id.clone())
            }
            _ => true,
        })
        .collect();
    kept.reverse();
    kept
}

impl EventSink for Journal {
    fn emit(&self, envelope: &Envelope) {
        if let Err(e) = self.append(envelope) {
            tracing::error!("couldn't journal an event: {e:#}");
        }
    }

    fn engine_event(&self, event: &EngineEvent) {
        let keeps = |project: &str| self.keeps_folders.get().is_some_and(|keeps| keeps(project));
        let recorded = match event {
            EngineEvent::FoldersChanged {
                project_id,
                folders,
            } if keeps(project_id) => self.record_folders(project_id, folders.clone()),
            EngineEvent::RecurringSchedulesChanged {
                project_id,
                schedules,
            } if keeps(project_id) => self.record_recurring(project_id, schedules.clone()),
            _ => Ok(()),
        };
        if let Err(e) = recorded {
            tracing::error!("couldn't record a shared project's item: {e:#}");
        }
        self.broadcast(event.clone());
    }
}

/// One subscriber's view of the stream: what was recorded after its
/// cursor, then live frames, each passed through its filter.
pub struct Feed {
    recorded: VecDeque<Frame>,
    live: broadcast::Receiver<Frame>,
    /// The last position handed out, or the cursor it started from.
    sent: u64,
    filter: Filter,
}

impl Feed {
    /// The next frame, recorded or live. `None` when it fell too far
    /// behind: the client resumes from its cursor. Cancel-safe.
    pub async fn next(&mut self) -> Option<Frame> {
        match self.next_recorded() {
            Some(frame) => Some(frame),
            None => self.next_live().await,
        }
    }

    /// The next recorded frame the subscriber may see; `None` once they're
    /// all handed out, and what follows is live.
    pub fn next_recorded(&mut self) -> Option<Frame> {
        while let Some(frame) = self.recorded.pop_front() {
            self.sent = self.sent.max(position(&frame));
            if (self.filter)(&frame) {
                return Some(frame);
            }
        }
        None
    }

    /// The next live frame the subscriber may see, skipping what was
    /// recorded. `None` when it fell too far behind. Cancel-safe.
    pub async fn next_live(&mut self) -> Option<Frame> {
        loop {
            let frame = self.live.recv().await.ok()?;
            let n = position(&frame);
            if n != 0 {
                if n <= self.sent {
                    continue;
                }
                self.sent = n;
            }
            if (self.filter)(&frame) {
                return Some(frame);
            }
        }
    }

    /// The last position handed out or skipped: the cursor to resume from.
    pub fn sent(&self) -> u64 {
        self.sent
    }
}

/// Every frame, unfiltered: for the owner.
pub fn everything() -> Filter {
    Box::new(|_| true)
}

pub fn position(frame: &Frame) -> u64 {
    match frame {
        Frame::Event { n, .. } | Frame::Project { n, .. } => *n,
        Frame::Engine { .. } => 0,
    }
}

/// The last position of the stream at `path`, whose frames are `frames`:
/// the last frame's, or where an earlier run ended if nothing came since.
fn last_position(path: &Path, frames: &[Frame]) -> Result<u64> {
    if let Some(frame) = frames.last() {
        return Ok(position(frame));
    }
    let Ok(file) = File::open(path) else {
        return Ok(0);
    };
    let restart = BufReader::new(file)
        .split(b'\n')
        .map_while(std::result::Result::ok)
        .filter_map(|line| serde_json::from_slice::<Restart>(&line).ok())
        .last();
    Ok(restart.map_or(0, |r| r.restart))
}

/// The recorded frames after `after`. A line torn by a crash is skipped.
fn read(path: &Path, after: u64) -> Result<Vec<Frame>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    Ok(BufReader::new(file)
        .split(b'\n')
        .map_while(std::result::Result::ok)
        .filter_map(|line| serde_json::from_slice::<Frame>(&line).ok())
        .filter(|frame| position(frame) > after)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(agent: &str, text: &str) -> Envelope {
        Envelope {
            seq: 1,
            agent_id: agent.into(),
            at: 0,
            by: None,
            event: AgentEvent::Notice {
                message: text.into(),
            },
            loop_owner: None,
        }
    }

    async fn positions(feed: &mut Feed, count: usize) -> Vec<u64> {
        let mut out = Vec::new();
        for _ in 0..count {
            out.push(position(&feed.next().await.unwrap()));
        }
        out
    }

    #[tokio::test]
    async fn positions_keep_growing_across_reopens_and_resume_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stream.jsonl");
        let journal = Journal::open(path.clone()).unwrap();
        journal.emit(&notice("t", "a"));
        journal.emit(&notice("t", "b"));
        drop(journal);

        let journal = Journal::open(path).unwrap();
        assert_eq!(journal.end(), 2);
        journal.emit(&notice("t", "c"));
        let mut feed = journal.subscribe(1, everything()).unwrap();
        journal.emit(&notice("t", "d"));
        assert_eq!(positions(&mut feed, 3).await, vec![2, 3, 4]);
        assert!(!journal.is_stale(4));
        assert!(journal.is_stale(5));
    }

    #[tokio::test]
    async fn filters_apply_to_recorded_and_live_frames() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::open(dir.path().join("stream.jsonl")).unwrap();
        journal.emit(&notice("mine", "a"));
        journal.emit(&notice("theirs", "b"));
        journal
            .record_project("p", None, ProjectEvent::Unshared)
            .unwrap();
        let only_mine: Filter = Box::new(
            |frame| matches!(frame, Frame::Event { envelope, .. } if envelope.agent_id == "mine"),
        );
        let mut feed = journal.subscribe(0, only_mine).unwrap();
        journal.emit(&notice("theirs", "c"));
        journal.emit(&notice("mine", "d"));
        assert_eq!(positions(&mut feed, 2).await, vec![1, 5]);
    }

    fn folders_news(project: &str, names: &[&str]) -> EngineEvent {
        EngineEvent::FoldersChanged {
            project_id: project.into(),
            folders: names
                .iter()
                .enumerate()
                .map(|(order, name)| ThreadFolder {
                    id: format!("f_{name}"),
                    name: (*name).into(),
                    parent_id: None,
                    order: order as u32,
                })
                .collect(),
        }
    }

    /// The folder lists recorded as project items, oldest first.
    fn recorded_folders(journal: &Journal) -> Vec<(String, Vec<String>)> {
        let mut feed = journal.subscribe(0, everything()).unwrap();
        std::iter::from_fn(|| feed.next_recorded())
            .filter_map(|frame| match frame {
                Frame::Project { envelope, .. } => match envelope.event {
                    ProjectEvent::FoldersChanged { folders } => Some((
                        envelope.project_id,
                        folders.into_iter().map(|f| f.name).collect(),
                    )),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_shared_projects_folders_are_recorded_once_per_change() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::open(dir.path().join("stream.jsonl")).unwrap();
        // Before a host keeps any, folder news is live only; and a project
        // without folders has nothing to record.
        journal.engine_event(&folders_news("p_shop", &["UI"]));
        journal.record_folders("p_blog", vec![]).unwrap();
        journal.keep_folders_of(|project| project == "p_shop");
        journal.engine_event(&folders_news("p_shop", &["UI"]));
        journal.engine_event(&folders_news("p_shop", &["UI"]));
        journal.engine_event(&folders_news("p_blog", &["Drafts"]));
        journal.engine_event(&folders_news("p_shop", &["UI", "Tests"]));
        journal
            .record_folders("p_shop", vec![])
            .and_then(|()| journal.record_folders("p_shop", vec![]))
            .unwrap();
        assert_eq!(
            recorded_folders(&journal),
            [
                ("p_shop".to_owned(), vec!["UI".to_owned()]),
                ("p_shop".into(), vec!["UI".into(), "Tests".into()]),
                ("p_shop".into(), vec![]),
            ]
        );
    }

    #[test]
    fn a_stream_begun_again_carries_only_each_projects_latest_folders() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stream.jsonl");
        let journal = Journal::begin(path.clone()).unwrap();
        journal.keep_folders_of(|_| true);
        journal.engine_event(&folders_news("p_shop", &["UI"]));
        journal.engine_event(&folders_news("p_blog", &["Drafts"]));
        journal
            .record_project("p_shop", None, ProjectEvent::Unshared)
            .unwrap();
        journal.engine_event(&folders_news("p_shop", &["Tests"]));
        drop(journal);

        let journal = Journal::begin(path).unwrap();
        assert_eq!(
            recorded_folders(&journal),
            [
                ("p_blog".to_owned(), vec!["Drafts".to_owned()]),
                ("p_shop".into(), vec!["Tests".into()]),
            ]
        );
        let mut feed = journal.subscribe(0, everything()).unwrap();
        let unshared = std::iter::from_fn(|| feed.next_recorded()).any(|frame| {
            matches!(frame, Frame::Project { envelope, .. } if envelope.event == ProjectEvent::Unshared)
        });
        assert!(unshared);
        // What it carried is what it knows: the same list isn't recorded again.
        journal.keep_folders_of(|_| true);
        journal.engine_event(&folders_news("p_shop", &["Tests"]));
        assert_eq!(recorded_folders(&journal).len(), 2);
    }

    #[test]
    fn a_stream_begun_again_continues_its_numbering_and_marks_old_cursors_stale() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stream.jsonl");
        let journal = Journal::begin(path.clone()).unwrap();
        journal.emit(&notice("t", "a"));
        journal.emit(&notice("t", "b"));
        drop(journal);

        let journal = Journal::begin(path.clone()).unwrap();
        assert_eq!(journal.end(), 2);
        assert!(journal.is_stale(1) && journal.is_stale(2));
        assert!(!journal.is_stale(0));
        journal
            .record_project("p", None, ProjectEvent::Unshared)
            .unwrap();
        drop(journal);
        // Begun again, the project item is carried over and the numbering holds.
        let journal = Journal::begin(path).unwrap();
        assert_eq!(journal.end(), 4);
        assert!(journal.is_stale(3));
        let mut feed = journal.subscribe(0, everything()).unwrap();
        let carried = feed.next_recorded().unwrap();
        assert!(matches!(carried, Frame::Project { n: 4, ref envelope } if envelope.seq == 4));
        assert!(feed.next_recorded().is_none());
        journal.emit(&notice("t", "c"));
        assert_eq!(journal.end(), 5);
    }
}
