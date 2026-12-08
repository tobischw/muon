//! What each agent has read, per file version, so `read_file` can skip
//! content the model already has and `edit_file` can tell which of several
//! matches the agent was looking at.
//!
//! Two sets of line spans per file, both for one version (content hash):
//! `sent`, lines whose text is in the model's history as read output; and
//! `known`, lines the agent has seen or written itself, which survive its
//! own edits (shifted to where they moved). Another writer changing the
//! file starts it over. Server-side compaction can drop old reads from the
//! model's view, so the runner resets everything when it happens.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Lines `start..=end` (1-based), read or written at `step`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start: usize,
    end: usize,
    step: u32,
}

#[derive(Debug, Default)]
struct FileReads {
    hash: u64,
    sent: Vec<Span>,
    known: Vec<Span>,
    /// When the outline was last sent.
    outline: Option<u32>,
}

impl FileReads {
    fn new(hash: u64) -> Self {
        Self {
            hash,
            ..Self::default()
        }
    }
}

#[derive(Debug, Default)]
struct State {
    /// The agent's current model step; it counts up from 1 and never resets.
    step: u32,
    files: HashMap<PathBuf, FileReads>,
}

/// One agent's reads. Shared by its tool calls, including parallel ones.
#[derive(Debug, Default)]
pub struct ReadLedger(Mutex<State>);

/// An earlier read that covers what's being asked for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EarlierRead {
    /// The latest step that sent any of it.
    pub step: u32,
    /// How many steps ago that was.
    pub ago: u32,
}

/// One replacement an edit made, in line numbers of the text it was applied to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hunk {
    /// The first line it touched.
    pub line: usize,
    /// The last line the old text touched, and the last the new text does.
    pub old_end: usize,
    pub new_end: usize,
    /// How far the lines after it moved.
    pub delta: isize,
}

impl Hunk {
    /// `old` replaced by `new`, starting on `line`.
    pub fn new(line: usize, old: &str, new: &str) -> Self {
        // A text ending in a line break doesn't reach into the line after it.
        let last = |text: &str| {
            let breaks = text.matches('\n').count();
            line + breaks - usize::from(breaks > 0 && text.ends_with('\n'))
        };
        Self {
            line,
            old_end: last(old),
            new_end: last(new),
            delta: new.matches('\n').count() as isize - old.matches('\n').count() as isize,
        }
    }

    fn shift(&self, line: usize) -> usize {
        (line as isize + self.delta) as usize
    }

    /// Spans after this replacement: shifted below it, cut around it.
    fn shift_sent(&self, spans: &[Span]) -> Vec<Span> {
        let shift = |line| self.shift(line);
        let mut out = Vec::new();
        for span in spans {
            if span.end < self.line {
                out.push(*span);
            } else if span.start > self.old_end {
                out.push(Span {
                    start: shift(span.start),
                    end: shift(span.end),
                    ..*span
                });
            } else {
                // The changed lines are no longer what the model was sent.
                if span.start < self.line {
                    out.push(Span {
                        end: self.line - 1,
                        ..*span
                    });
                }
                if span.end > self.old_end {
                    out.push(Span {
                        start: self.new_end + 1,
                        end: shift(span.end),
                        ..*span
                    });
                }
            }
        }
        out
    }

    /// Spans after this replacement: shifted, and the new text joins what
    /// the agent knows (it wrote it).
    fn shift_known(&self, spans: &[Span], step: u32) -> Vec<Span> {
        let shift = |line| self.shift(line);
        let mut out: Vec<Span> = spans
            .iter()
            .map(|span| {
                if span.end < self.line {
                    *span
                } else if span.start > self.old_end {
                    Span {
                        start: shift(span.start),
                        end: shift(span.end),
                        ..*span
                    }
                } else {
                    Span {
                        start: span.start.min(self.line),
                        end: shift(span.end).max(self.new_end),
                        ..*span
                    }
                }
            })
            .collect();
        out.push(Span {
            start: self.line,
            end: self.new_end,
            step,
        });
        out
    }
}

/// A file version's identity. Only compared within one run of the app.
pub fn content_hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl ReadLedger {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().expect("read ledger lock")
    }

    /// A new model step began.
    pub fn next_step(&self) {
        self.state().step += 1;
    }

    /// Forget every read (after compaction): the model may no longer see them.
    pub fn reset(&self) {
        self.state().files.clear();
    }

    /// The reads of `path` at version `hash`, started over if it changed.
    fn file<'a>(state: &'a mut State, path: &Path, hash: u64) -> &'a mut FileReads {
        let file = state
            .files
            .entry(path.to_path_buf())
            .or_insert_with(|| FileReads::new(hash));
        if file.hash != hash {
            *file = FileReads::new(hash);
        }
        file
    }

    fn earlier(state: &State, step: u32) -> EarlierRead {
        EarlierRead {
            step,
            ago: state.step.saturating_sub(step),
        }
    }

    /// When lines `start..=end` of this version were all already sent.
    pub fn already_sent(
        &self,
        path: &Path,
        hash: u64,
        start: usize,
        end: usize,
    ) -> Option<EarlierRead> {
        let state = self.state();
        let file = state.files.get(path).filter(|f| f.hash == hash)?;
        let step = covering_step(&file.sent, start, end)?;
        Some(Self::earlier(&state, step))
    }

    /// When this version's outline was already sent.
    pub fn outline_sent(&self, path: &Path, hash: u64) -> Option<EarlierRead> {
        let state = self.state();
        let file = state.files.get(path).filter(|f| f.hash == hash)?;
        file.outline.map(|step| Self::earlier(&state, step))
    }

    /// The model was sent lines `start..=end` of this version.
    pub fn record_read(&self, path: &Path, hash: u64, start: usize, end: usize) {
        if end < start {
            return;
        }
        let mut state = self.state();
        let step = state.step;
        let file = Self::file(&mut state, path, hash);
        let span = Span { start, end, step };
        file.sent.push(span);
        file.known.push(span);
    }

    /// The model was sent this version's outline.
    pub fn record_outline(&self, path: &Path, hash: u64) {
        let mut state = self.state();
        let step = state.step;
        Self::file(&mut state, path, hash).outline = Some(step);
    }

    /// The agent last saw `path` (read, edited or wrote it) at a version
    /// other than `hash`: someone else changed it since. False for a file
    /// it hasn't seen, or not since its reads were forgotten.
    pub fn changed_since_seen(&self, path: &Path, hash: u64) -> bool {
        self.state().files.get(path).is_some_and(|f| f.hash != hash)
    }

    /// Lines of this version the agent has seen or written, as `(start, end)`.
    pub fn known(&self, path: &Path, hash: u64) -> Vec<(usize, usize)> {
        let state = self.state();
        state
            .files
            .get(path)
            .filter(|f| f.hash == hash)
            .map(|f| f.known.iter().map(|s| (s.start, s.end)).collect())
            .unwrap_or_default()
    }

    /// The agent edited version `old_hash` into `new_hash` with `hunks`,
    /// applied in order. What it knew moves with the text; edited lines
    /// leave `sent`, since the model never saw them as they are now.
    pub fn record_edit(&self, path: &Path, old_hash: u64, new_hash: u64, hunks: &[Hunk]) {
        let mut state = self.state();
        let step = state.step;
        let file = Self::file(&mut state, path, old_hash);
        for hunk in hunks {
            file.sent = hunk.shift_sent(&file.sent);
            file.known = hunk.shift_known(&file.known, step);
        }
        file.hash = new_hash;
        // An outline from before the edit has stale line numbers.
        file.outline = None;
    }

    /// The agent wrote the whole file: it knows every line, but was sent none.
    pub fn record_write(&self, path: &Path, hash: u64, lines: usize) {
        let mut state = self.state();
        let step = state.step;
        let file = Self::file(&mut state, path, hash);
        *file = FileReads::new(hash);
        if lines > 0 {
            file.known.push(Span {
                start: 1,
                end: lines,
                step,
            });
        }
    }
}

/// Spans after `hunk`, for an edit that checks its next match
/// against what the agent knew before it wrote anything.
pub fn shift_known(spans: &[(usize, usize)], hunk: &Hunk) -> Vec<(usize, usize)> {
    let spans: Vec<Span> = spans
        .iter()
        .map(|&(start, end)| Span {
            start,
            end,
            step: 0,
        })
        .collect();
    hunk.shift_known(&spans, 0)
        .into_iter()
        .map(|s| (s.start, s.end))
        .collect()
}

/// Whether lines `start..=end` are all inside `spans`.
pub fn covered(spans: &[(usize, usize)], start: usize, end: usize) -> bool {
    let spans: Vec<Span> = spans
        .iter()
        .map(|&(start, end)| Span {
            start,
            end,
            step: 0,
        })
        .collect();
    covering_step(&spans, start, end).is_some()
}

/// The latest step among `spans` if together they cover `start..=end`.
fn covering_step(spans: &[Span], start: usize, end: usize) -> Option<u32> {
    let mut sorted: Vec<&Span> = spans
        .iter()
        .filter(|s| s.end >= start && s.start <= end)
        .collect();
    sorted.sort_by_key(|s| s.start);
    let mut next = start;
    let mut step = 0;
    for span in sorted {
        if span.start > next {
            return None;
        }
        if span.end >= next {
            next = span.end + 1;
        }
        step = step.max(span.step);
        if next > end {
            return Some(step);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ledger_at(step: u32) -> ReadLedger {
        let ledger = ReadLedger::default();
        for _ in 0..step {
            ledger.next_step();
        }
        ledger
    }

    #[test]
    fn re_reads_of_unchanged_ranges_are_found() {
        let ledger = ledger_at(2);
        let path = Path::new("/w/a.rs");
        ledger.record_read(path, 7, 1, 80);
        ledger.next_step();
        ledger.record_read(path, 7, 81, 120);
        ledger.next_step();
        assert_eq!(
            ledger.already_sent(path, 7, 40, 100),
            Some(EarlierRead { step: 3, ago: 1 })
        );
        assert_eq!(
            ledger.already_sent(path, 7, 100, 121),
            None,
            "line 121 is new"
        );
        assert_eq!(ledger.already_sent(path, 8, 1, 10), None, "another version");
    }

    #[test]
    fn a_changed_file_starts_over_and_a_reset_forgets_everything() {
        let ledger = ledger_at(1);
        let path = Path::new("/w/a.rs");
        ledger.record_read(path, 1, 1, 10);
        ledger.record_outline(path, 1);
        ledger.record_read(path, 2, 5, 6);
        assert_eq!(ledger.already_sent(path, 1, 1, 10), None);
        assert_eq!(ledger.outline_sent(path, 2), None);
        assert_eq!(ledger.known(path, 2), vec![(5, 6)]);

        ledger.record_outline(path, 2);
        ledger.reset();
        assert_eq!(ledger.already_sent(path, 2, 5, 6), None);
        assert_eq!(ledger.outline_sent(path, 2), None);
    }

    #[test]
    fn own_edits_move_what_the_agent_knows() {
        let ledger = ledger_at(1);
        let path = Path::new("/w/a.rs");
        ledger.record_read(path, 1, 10, 20);
        ledger.record_read(path, 1, 50, 60);
        // Lines 15-16 became 15-18: two lines longer.
        let hunk = Hunk::new(15, "a\nb", "a\nb\nc\nd");
        ledger.record_edit(path, 1, 2, &[hunk]);
        assert_eq!(ledger.known(path, 2), vec![(10, 22), (52, 62), (15, 18)]);
        assert!(ledger.already_sent(path, 2, 52, 62).is_some(), "shifted");
        assert!(
            ledger.already_sent(path, 2, 10, 14).is_some(),
            "above the edit"
        );
        assert_eq!(ledger.already_sent(path, 2, 10, 20), None, "edited lines");
        assert!(
            ledger.already_sent(path, 2, 19, 22).is_some(),
            "below the edit"
        );
    }

    #[test]
    fn a_whole_write_is_known_but_not_sent() {
        let ledger = ledger_at(1);
        let path = Path::new("/w/a.rs");
        ledger.record_write(path, 3, 12);
        assert_eq!(ledger.known(path, 3), vec![(1, 12)]);
        assert_eq!(ledger.already_sent(path, 3, 1, 1), None);
    }

    #[test]
    fn coverage_joins_adjacent_spans() {
        assert!(covered(&[(1, 5), (6, 9)], 2, 9));
        assert!(!covered(&[(1, 5), (7, 9)], 2, 9));
        assert!(covered(&[(1, 50)], 10, 10));
    }
}
