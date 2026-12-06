//! A process's output in memory: its first bytes and its latest ones, so a
//! chatty process can't grow without bound but its start (the command's
//! banner, the first error) and where it is now both stay visible.

use std::collections::VecDeque;

use super::plain::plain;

/// Bytes kept from the start of the output.
const HEAD_BYTES: usize = 128 * 1024;
/// Bytes kept from the end, on top of the head: about 2 MB per process in all.
const TAIL_BYTES: usize = 2 * 1024 * 1024 - HEAD_BYTES;

pub struct OutputBuffer {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    /// Every byte ever pushed, kept or not: the end offset.
    total: u64,
    head_cap: usize,
    tail_cap: usize,
}

/// The kept bytes from some offset on: what's left of the head, how many
/// bytes after it were dropped, and the kept latest bytes.
pub struct Retained {
    pub head: Vec<u8>,
    pub omitted: u64,
    pub tail: Vec<u8>,
}

impl Default for OutputBuffer {
    fn default() -> Self {
        Self::with_caps(HEAD_BYTES, TAIL_BYTES)
    }
}

impl OutputBuffer {
    fn with_caps(head_cap: usize, tail_cap: usize) -> Self {
        Self {
            head: Vec::new(),
            tail: VecDeque::new(),
            total: 0,
            head_cap,
            tail_cap,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.total += bytes.len() as u64;
        let to_head = bytes.len().min(self.head_cap - self.head.len());
        self.head.extend_from_slice(&bytes[..to_head]);
        self.tail.extend(&bytes[to_head..]);
        let excess = self.tail.len().saturating_sub(self.tail_cap);
        self.tail.drain(..excess);
    }

    /// Offset just past the last byte pushed.
    pub fn end(&self) -> u64 {
        self.total
    }

    /// What's kept from `from` on.
    pub fn retained_from(&self, from: u64) -> Retained {
        let head_len = self.head.len() as u64;
        let tail_start = self.total - self.tail.len() as u64;
        let head = match usize::try_from(from) {
            Ok(from) if from < self.head.len() => self.head[from..].to_vec(),
            _ => Vec::new(),
        };
        let skip_in_tail = from.saturating_sub(tail_start).min(self.tail.len() as u64) as usize;
        let tail: Vec<u8> = self.tail.iter().skip(skip_in_tail).copied().collect();
        let omitted = tail_start.saturating_sub(from.max(head_len));
        Retained {
            head,
            omitted,
            tail,
        }
    }
}

impl Retained {
    /// At most `max` bytes, the latest ones; what's cut counts as omitted.
    pub fn latest(mut self, max: usize) -> Self {
        if self.head.len() + self.tail.len() <= max {
            return self;
        }
        // Contiguous output can be cut anywhere; across a gap the head goes first.
        let mut bytes = std::mem::take(&mut self.head);
        if self.omitted == 0 {
            bytes.append(&mut self.tail);
        } else {
            self.omitted += bytes.len() as u64;
            bytes = std::mem::take(&mut self.tail);
        }
        let cut = bytes.len().saturating_sub(max);
        bytes.drain(..cut);
        self.omitted += cut as u64;
        self.tail = bytes;
        self
    }

    /// At most `keep` bytes from each end; the middle counts as omitted.
    pub fn ends(mut self, keep: usize) -> Self {
        let mut all = std::mem::take(&mut self.head);
        let mut tail = std::mem::take(&mut self.tail);
        if self.omitted == 0 {
            all.append(&mut tail);
            let cut = all.len().saturating_sub(2 * keep);
            if cut == 0 {
                self.head = all;
                return self;
            }
            self.tail = all.split_off(keep + cut);
            all.truncate(keep);
            self.head = all;
            self.omitted = cut as u64;
            return self;
        }
        let head_cut = all.len().saturating_sub(keep);
        let tail_cut = tail.len().saturating_sub(keep);
        all.truncate(keep);
        tail.drain(..tail_cut);
        self.head = all;
        self.tail = tail;
        self.omitted += (head_cut + tail_cut) as u64;
        self
    }

    /// As plain text for a model (see [`plain`]), with a line marking the
    /// omitted bytes, if any.
    pub fn into_text(self) -> String {
        let head = plain(&String::from_utf8_lossy(&self.head));
        let tail = plain(&String::from_utf8_lossy(&self.tail));
        match (self.omitted, head.is_empty()) {
            (0, _) => format!("{head}{tail}"),
            (omitted, true) => format!("… {omitted} bytes omitted …\n{tail}"),
            (omitted, false) => format!("{head}\n… {omitted} bytes omitted …\n{tail}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(bytes: &[u8]) -> &str {
        std::str::from_utf8(bytes).unwrap()
    }

    #[test]
    fn keeps_the_start_and_the_latest() {
        let mut buffer = OutputBuffer::with_caps(4, 6);
        buffer.push(b"abcdefgh");
        buffer.push(b"ijklmnop");
        assert_eq!(buffer.end(), 16);
        let all = buffer.retained_from(0);
        assert_eq!(text(&all.head), "abcd");
        assert_eq!(all.omitted, 6);
        assert_eq!(text(&all.tail), "klmnop");
    }

    #[test]
    fn reads_from_an_offset() {
        let mut buffer = OutputBuffer::with_caps(4, 6);
        buffer.push(b"abcdefghijklmnop");
        let from_head = buffer.retained_from(2);
        assert_eq!((text(&from_head.head), from_head.omitted), ("cd", 6));
        let in_gap = buffer.retained_from(7);
        assert_eq!((in_gap.head.len(), in_gap.omitted), (0, 3));
        assert_eq!(text(&in_gap.tail), "klmnop");
        let in_tail = buffer.retained_from(13);
        assert_eq!((in_tail.omitted, text(&in_tail.tail)), (0, "nop"));
        assert!(buffer.retained_from(16).tail.is_empty());
        assert!(buffer.retained_from(99).tail.is_empty());
    }

    #[test]
    fn short_output_is_kept_whole() {
        let mut buffer = OutputBuffer::default();
        buffer.push(b"hello\n");
        assert_eq!(buffer.retained_from(0).into_text(), "hello\n");
    }

    #[test]
    fn text_is_plain_but_the_bytes_stay_raw() {
        let mut buffer = OutputBuffer::default();
        buffer.push(b"\x1b[32mok\x1b[0m\r\n");
        assert_eq!(buffer.retained_from(0).head, b"\x1b[32mok\x1b[0m\r\n");
        assert_eq!(buffer.retained_from(0).into_text(), "ok\n");
    }

    #[test]
    fn latest_keeps_the_newest_bytes() {
        let mut buffer = OutputBuffer::with_caps(4, 6);
        buffer.push(b"abcdefgh");
        let latest = buffer.retained_from(0).latest(5);
        assert_eq!(
            (latest.head.len(), latest.omitted, text(&latest.tail)),
            (0, 3, "defgh")
        );
        let latest = buffer.retained_from(0).latest(2);
        assert_eq!((latest.omitted, text(&latest.tail)), (6, "gh"));
    }

    #[test]
    fn ends_keep_both_sides() {
        let mut buffer = OutputBuffer::with_caps(100, 100);
        buffer.push(b"0123456789");
        let ends = buffer.retained_from(0).ends(3);
        assert_eq!(ends.into_text(), "012\n… 4 bytes omitted …\n789");
        let mut buffer = OutputBuffer::with_caps(4, 4);
        buffer.push(b"0123456789ab");
        let ends = buffer.retained_from(0).ends(2);
        assert_eq!(ends.into_text(), "01\n… 8 bytes omitted …\nab");
    }
}
