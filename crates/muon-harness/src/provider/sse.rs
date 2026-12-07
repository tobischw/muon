//! Minimal Server-Sent Events decoder for the Messages API stream.

/// One decoded SSE message: the `event:` name and the joined `data:` lines.
#[derive(Debug, PartialEq, Eq)]
pub struct SseMessage {
    pub event: String,
    pub data: String,
}

/// The longest line kept while waiting for its end. A larger one is dropped
/// rather than buffered without bound; no API sends lines anywhere near it.
const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;

/// Accumulates raw bytes and yields complete messages.
///
/// Bytes are buffered until a whole line has arrived, so a UTF-8 character
/// split across network chunks is decoded intact rather than as U+FFFD.
#[derive(Default)]
pub struct SseDecoder {
    /// Bytes after the last complete line.
    partial_line: Vec<u8>,
    /// Fields of the message being read.
    event: Option<String>,
    data: Vec<String>,
}

impl SseDecoder {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseMessage> {
        self.partial_line.extend_from_slice(chunk);
        let Some(last_newline) = self.partial_line.iter().rposition(|&b| b == b'\n') else {
            if self.partial_line.len() > MAX_LINE_BYTES {
                tracing::warn!("dropped an SSE line over {MAX_LINE_BYTES} bytes");
                self.partial_line.clear();
            }
            return Vec::new();
        };
        // `\n` never occurs inside a multi-byte character, so complete lines
        // are complete UTF-8.
        let lines: Vec<u8> = self.partial_line.drain(..=last_newline).collect();
        String::from_utf8_lossy(&lines)
            .lines()
            .filter_map(|line| self.read_line(line))
            .collect()
    }

    /// The message the stream ended in, when its closing blank line never came.
    pub fn finish(&mut self) -> Option<SseMessage> {
        let rest = std::mem::take(&mut self.partial_line);
        let line = String::from_utf8_lossy(&rest);
        let line = line.trim_end_matches('\r');
        if !line.is_empty() {
            self.read_line(line);
        }
        self.dispatch()
    }

    /// Record one line; a blank line ends the message being read.
    fn read_line(&mut self, line: &str) -> Option<SseMessage> {
        if line.is_empty() {
            return self.dispatch();
        }
        if let Some(value) = line.strip_prefix("event:") {
            self.event = Some(value.trim().to_owned());
        } else if let Some(value) = line.strip_prefix("data:") {
            self.data
                .push(value.strip_prefix(' ').unwrap_or(value).to_owned());
        }
        None
    }

    fn dispatch(&mut self) -> Option<SseMessage> {
        let event = self.event.take().unwrap_or_else(|| "message".into());
        let data = std::mem::take(&mut self.data);
        (!data.is_empty()).then(|| SseMessage {
            event,
            data: data.join("\n"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_messages_split_across_chunks() {
        let mut decoder = SseDecoder::default();
        assert!(decoder.push(b"event: ping\ndata: {\"a\"").is_empty());
        let messages = decoder.push(b":1}\n\nevent: message_stop\r\ndata: {}\r\n\r\n");
        assert_eq!(
            messages,
            vec![
                SseMessage {
                    event: "ping".into(),
                    data: "{\"a\":1}".into()
                },
                SseMessage {
                    event: "message_stop".into(),
                    data: "{}".into()
                },
            ]
        );
    }

    #[test]
    fn the_last_message_counts_without_its_closing_blank_line() {
        let mut decoder = SseDecoder::default();
        assert!(decoder.push(b"event: done\ndata: {}").is_empty());
        assert_eq!(
            decoder.finish(),
            Some(SseMessage {
                event: "done".into(),
                data: "{}".into()
            })
        );
        assert_eq!(decoder.finish(), None, "nothing is left after");
    }

    #[test]
    fn drops_a_line_that_never_ends() {
        let mut decoder = SseDecoder::default();
        let huge = vec![b'x'; MAX_LINE_BYTES + 1];
        assert!(decoder.push(&huge).is_empty());
        let messages = decoder.push(b"\ndata: ok\n\n");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].data, "ok");
    }

    #[test]
    fn keeps_characters_split_across_chunks_intact() {
        let stream = "event: delta\ndata: {\"text\":\"héllo 🙂\"}\r\n\r\n".as_bytes();
        let mut decoder = SseDecoder::default();
        // One byte at a time splits every multi-byte character.
        let messages: Vec<SseMessage> = stream
            .chunks(1)
            .flat_map(|byte| decoder.push(byte))
            .collect();
        assert_eq!(
            messages,
            vec![SseMessage {
                event: "delta".into(),
                data: "{\"text\":\"héllo 🙂\"}".into()
            }]
        );
    }
}
