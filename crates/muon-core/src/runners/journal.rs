//! A served runner's stream on disk (`<data>/stream.jsonl`): every envelope
//! its engine delivers, in order, numbered 1, 2, 3, … across restarts.
//! Unlike the engine's own history it keeps every delta and every
//! `deleted`, so a client can resume from any position with no gaps and no
//! repeats (docs/remote-runners.md §6).

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Result;
use tokio::sync::broadcast;

use super::wire::Frame;
use crate::engine::EventSink;
use crate::protocol::{AgentEvent, EngineEvent, Envelope};

/// Live frames a slow client may fall behind by before it's dropped (it
/// then resumes from its cursor).
const LIVE_BACKLOG: usize = 4096;

pub struct Journal {
    path: PathBuf,
    state: Mutex<State>,
    live: broadcast::Sender<Frame>,
}

struct State {
    log: BufWriter<File>,
    last: u64,
}

impl Journal {
    pub fn open(path: PathBuf) -> Result<Self> {
        let last = read(&path, 0)?.last().map_or(0, position);
        let log = BufWriter::new(OpenOptions::new().create(true).append(true).open(&path)?);
        Ok(Self {
            path,
            state: Mutex::new(State { log, last }),
            live: broadcast::channel(LIVE_BACKLOG).0,
        })
    }

    /// The last position written.
    pub fn end(&self) -> u64 {
        self.state.lock().expect("journal lock").last
    }

    /// What was recorded after `after`, and a receiver for everything after
    /// that. Taken under the journal's lock, so the two meet exactly.
    pub fn subscribe(&self, after: u64) -> Result<(Vec<Frame>, broadcast::Receiver<Frame>)> {
        let receiver = {
            let mut state = self.state.lock().expect("journal lock");
            state.log.flush()?;
            self.live.subscribe()
        };
        // Frames written after the receiver was made are also in the file;
        // the receiver skips what this returns.
        let recorded = read(&self.path, after)?;
        Ok((recorded, receiver))
    }

    fn append(&self, envelope: &Envelope) -> Result<()> {
        let mut state = self.state.lock().expect("journal lock");
        state.last += 1;
        let frame = Frame::Event {
            n: state.last,
            envelope: envelope.clone(),
        };
        serde_json::to_writer(&mut state.log, &frame)?;
        state.log.write_all(b"\n")?;
        if !matches!(
            envelope.event,
            AgentEvent::TextDelta { .. } | AgentEvent::ThinkingDelta { .. }
        ) {
            state.log.flush()?;
        }
        // No receivers is fine: nobody is connected.
        let _ = self.live.send(frame);
        Ok(())
    }
}

impl EventSink for Journal {
    fn emit(&self, envelope: &Envelope) {
        if let Err(e) = self.append(envelope) {
            tracing::error!("couldn't journal an event: {e:#}");
        }
    }

    fn engine_event(&self, event: &EngineEvent) {
        let _ = self.live.send(Frame::Engine {
            event: event.clone(),
        });
    }
}

pub fn position(frame: &Frame) -> u64 {
    match frame {
        Frame::Event { n, .. } | Frame::Project { n, .. } => *n,
        Frame::Engine { .. } => 0,
    }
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

    fn notice(text: &str) -> Envelope {
        Envelope {
            seq: 1,
            agent_id: "t".into(),
            at: 0,
            by: None,
            event: AgentEvent::Notice {
                message: text.into(),
            },
            loop_owner: None,
        }
    }

    #[test]
    fn positions_keep_growing_across_reopens_and_resume_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stream.jsonl");
        let journal = Journal::open(path.clone()).unwrap();
        journal.emit(&notice("a"));
        journal.emit(&notice("b"));
        drop(journal);

        let journal = Journal::open(path).unwrap();
        assert_eq!(journal.end(), 2);
        journal.emit(&notice("c"));
        let (recorded, mut live) = journal.subscribe(1).unwrap();
        let positions: Vec<u64> = recorded.iter().map(position).collect();
        assert_eq!(positions, vec![2, 3]);
        journal.emit(&notice("d"));
        assert_eq!(position(&live.try_recv().unwrap()), 4);
    }
}
