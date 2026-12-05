//! The AWS event stream framing (`application/vnd.amazon.eventstream`), in
//! which Bedrock streams responses: length-prefixed binary messages with
//! typed headers and CRC32 checksums, decoded by `aws-smithy-eventstream`.
//!
//! Each event becomes a message named by its `:event-type` with the payload
//! as data, the same shape Server-Sent Events decode to. An exception or
//! error message ends the stream with its message.

use aws_smithy_eventstream::frame::{DecodedFrame, MessageFrameDecoder};
use aws_smithy_types::event_stream::Message;
use bytes::BytesMut;
use serde_json::Value;

use super::sse::SseMessage;

#[derive(Default)]
pub(super) struct EventStreamDecoder {
    /// Bytes not yet decoded into a whole message.
    buffer: BytesMut,
    frames: MessageFrameDecoder,
}

impl EventStreamDecoder {
    /// The messages completed by `chunk`, in order. An `Err` is an exception
    /// the service sent, or a corrupt stream; the stream ends there.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Result<SseMessage, String>> {
        self.buffer.extend_from_slice(chunk);
        let mut messages = Vec::new();
        loop {
            match self.frames.decode_frame(&mut self.buffer) {
                Ok(DecodedFrame::Incomplete) => return messages,
                Ok(DecodedFrame::Complete(message)) => {
                    let read = read(&message);
                    let failed = read.is_err();
                    messages.push(read);
                    if failed {
                        return messages;
                    }
                }
                Err(e) => {
                    messages.push(Err(format!("The event stream is corrupt: {e}")));
                    return messages;
                }
            }
        }
    }
}

fn read(message: &Message) -> Result<SseMessage, String> {
    let header = |name: &str| {
        message
            .headers()
            .iter()
            .find(|h| h.name().as_str() == name)
            .and_then(|h| h.value().as_string().ok())
            .map(|value| value.as_str().to_owned())
    };
    let payload = String::from_utf8_lossy(message.payload()).into_owned();
    match header(":message-type").as_deref() {
        Some("event") => Ok(SseMessage {
            event: header(":event-type").unwrap_or_default(),
            data: payload,
        }),
        // A modeled error, such as `throttlingException`, with a JSON body.
        Some("exception") => {
            let kind = header(":exception-type").unwrap_or_else(|| "exception".into());
            let body = serde_json::from_str::<Value>(&payload).unwrap_or_default();
            let detail = body["message"]
                .as_str()
                .or(body["Message"].as_str())
                .unwrap_or(&payload);
            Err(format!("{kind}: {detail}"))
        }
        _ => {
            let code = header(":error-code").unwrap_or_else(|| "error".into());
            let detail = header(":error-message").unwrap_or(payload);
            Err(format!("{code}: {detail}"))
        }
    }
}

/// An encoded event, as a service would send it.
#[cfg(test)]
pub(super) fn frame(event_type: &str, payload: &str) -> Vec<u8> {
    encode(
        &[(":message-type", "event"), (":event-type", event_type)],
        payload,
    )
}

/// An encoded exception, as a service would send it.
#[cfg(test)]
pub(super) fn exception_frame(exception_type: &str, message: &str) -> Vec<u8> {
    let payload = serde_json::json!({ "message": message }).to_string();
    encode(
        &[
            (":message-type", "exception"),
            (":exception-type", exception_type),
            (":content-type", "application/json"),
        ],
        &payload,
    )
}

#[cfg(test)]
fn encode(headers: &[(&str, &str)], payload: &str) -> Vec<u8> {
    use aws_smithy_types::event_stream::{Header, HeaderValue};
    let headers = headers
        .iter()
        .map(|(name, value)| {
            Header::new(
                name.to_string(),
                HeaderValue::String(value.to_string().into()),
            )
        })
        .collect();
    let message = Message::new_from_parts(headers, payload.as_bytes().to_vec());
    let mut bytes = Vec::new();
    aws_smithy_eventstream::frame::write_message_to(&message, &mut bytes)
        .expect("test messages encode");
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_events_split_anywhere_and_stops_at_exceptions() {
        let mut stream = frame("chunk", r#"{"bytes":"eyJ9"}"#);
        stream.extend(frame("chunk", "{}"));
        stream.extend(exception_frame("throttlingException", "Too many tokens"));

        let mut decoder = EventStreamDecoder::default();
        // A byte at a time splits preludes, headers and payloads.
        let messages: Vec<Result<SseMessage, String>> = stream
            .chunks(1)
            .flat_map(|byte| decoder.push(byte))
            .collect();
        assert_eq!(
            messages[0],
            Ok(SseMessage {
                event: "chunk".into(),
                data: r#"{"bytes":"eyJ9"}"#.into()
            })
        );
        assert_eq!(messages.len(), 3);
        assert_eq!(
            messages[2],
            Err("throttlingException: Too many tokens".into())
        );
    }

    #[test]
    fn rejects_corrupt_frames() {
        let mut stream = frame("chunk", "{}");
        let last = stream.len() - 1;
        stream[last] ^= 0xff;
        let messages = EventStreamDecoder::default().push(&stream);
        assert!(matches!(&messages[..], [Err(e)] if e.contains("corrupt")));
    }
}
