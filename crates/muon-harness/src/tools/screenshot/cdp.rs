//! A minimal Chrome DevTools Protocol client: just the calls and events the
//! screenshot tool needs, for one page. Chrome speaks it over
//! `--remote-debugging-pipe` as JSON messages, each ended by a NUL byte.

use std::collections::VecDeque;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

/// Something the browser reported without being asked.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Event {
    pub method: String,
    pub params: Value,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum CdpError {
    #[error("the browser closed the connection")]
    Closed,
    #[error("the connection to the browser failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("{method} failed: {message}")]
    Command { method: String, message: String },
}

enum Message {
    Reply {
        id: u64,
        result: Result<Value, String>,
    },
    Event(Event),
}

impl Message {
    fn parse(mut value: Value) -> Option<Self> {
        if let Some(id) = value["id"].as_u64() {
            let result = match value.get_mut("error") {
                Some(error) => Err(error["message"]
                    .as_str()
                    .unwrap_or("unknown error")
                    .to_owned()),
                None => Ok(value["result"].take()),
            };
            return Some(Self::Reply { id, result });
        }
        let method = value["method"].as_str()?.to_owned();
        Some(Self::Event(Event {
            method,
            params: value["params"].take(),
        }))
    }
}

/// One connection to a browser. Calls go to the attached page once there is
/// one; events that arrive while a call waits for its reply are kept, in
/// order, for `next_event`.
pub(super) struct Connection<R, W> {
    reader: BufReader<R>,
    writer: W,
    next_id: u64,
    session: Option<String>,
    events: VecDeque<Event>,
    /// The message being read. It outlives a cancelled read, so a timeout
    /// in the middle of one doesn't lose the bytes it had read.
    partial: Vec<u8>,
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> Connection<R, W> {
    pub fn new(reader: R, writer: W) -> Self {
        Self {
            reader: BufReader::new(reader),
            writer,
            next_id: 0,
            session: None,
            events: VecDeque::new(),
            partial: Vec::new(),
        }
    }

    /// Send later calls to this page session (`Target.attachToTarget` with `flatten`).
    pub fn use_session(&mut self, id: String) {
        self.session = Some(id);
    }

    /// Run `method` and return its result.
    pub async fn call(&mut self, method: &str, params: Value) -> Result<Value, CdpError> {
        self.next_id += 1;
        let id = self.next_id;
        let mut message = json!({"id": id, "method": method, "params": params});
        if let Some(session) = &self.session {
            message["sessionId"] = json!(session);
        }
        let mut bytes = serde_json::to_vec(&message).expect("a JSON value serializes");
        bytes.push(0);
        self.writer.write_all(&bytes).await?;
        self.writer.flush().await?;
        loop {
            match self.read().await? {
                Message::Reply { id: got, result } if got == id => {
                    return result.map_err(|message| CdpError::Command {
                        method: method.to_owned(),
                        message,
                    });
                }
                // The reply to a call that was given up on.
                Message::Reply { .. } => {}
                Message::Event(event) => self.events.push_back(event),
            }
        }
    }

    /// The next event, kept or new. Safe to cancel.
    pub async fn next_event(&mut self) -> Result<Event, CdpError> {
        if let Some(event) = self.events.pop_front() {
            return Ok(event);
        }
        loop {
            if let Message::Event(event) = self.read().await? {
                return Ok(event);
            }
        }
    }

    /// The events kept so far, without waiting for more.
    pub fn take_events(&mut self) -> impl Iterator<Item = Event> + '_ {
        self.events.drain(..)
    }

    async fn read(&mut self) -> Result<Message, CdpError> {
        loop {
            let read = self.reader.read_until(0, &mut self.partial).await?;
            if read == 0 || self.partial.last() != Some(&0) {
                return Err(CdpError::Closed);
            }
            let mut bytes = std::mem::take(&mut self.partial);
            bytes.pop();
            // Anything that isn't a message is skipped rather than fatal.
            if let Some(message) = serde_json::from_slice(&bytes).ok().and_then(Message::parse) {
                return Ok(message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, DuplexStream, duplex};

    use super::*;

    /// A connection to a fake browser: what the client writes comes out of
    /// `browser_in`, and what's written to `browser_out` reaches the client.
    fn fake() -> (
        Connection<DuplexStream, DuplexStream>,
        DuplexStream,
        DuplexStream,
    ) {
        let (client_out, browser_in) = duplex(1 << 16);
        let (browser_out, client_in) = duplex(1 << 16);
        (
            Connection::new(client_in, client_out),
            browser_in,
            browser_out,
        )
    }

    async fn send(browser: &mut DuplexStream, message: Value) {
        let mut bytes = serde_json::to_vec(&message).unwrap();
        bytes.push(0);
        browser.write_all(&bytes).await.unwrap();
    }

    async fn received(browser: &mut DuplexStream) -> Value {
        let mut bytes = Vec::new();
        loop {
            let byte = browser.read_u8().await.unwrap();
            if byte == 0 {
                return serde_json::from_slice(&bytes).unwrap();
            }
            bytes.push(byte);
        }
    }

    #[tokio::test]
    async fn calls_wait_for_their_reply_and_keep_events_in_order() {
        let (mut cdp, mut browser_in, mut browser_out) = fake();
        let browser = tokio::spawn(async move {
            let call = received(&mut browser_in).await;
            assert_eq!(call["method"], "Page.navigate");
            assert_eq!(call["params"]["url"], "http://127.0.0.1:1/");
            assert!(call.get("sessionId").is_none());
            send(
                &mut browser_out,
                json!({"method": "Page.frameStartedLoading", "params": {"frameId": "f"}}),
            )
            .await;
            // Not JSON: skipped.
            browser_out.write_all(b"garbage\0").await.unwrap();
            send(&mut browser_out, json!({"id": 99, "result": {}})).await;
            send(
                &mut browser_out,
                json!({"method": "Page.loadEventFired", "params": {}}),
            )
            .await;
            send(
                &mut browser_out,
                json!({"id": call["id"], "result": {"frameId": "f"}}),
            )
            .await;
            send(
                &mut browser_out,
                json!({"method": "Network.loadingFinished", "params": {"requestId": "1"}}),
            )
            .await;

            let call = received(&mut browser_in).await;
            assert_eq!(call["sessionId"], "s1");
            send(
                &mut browser_out,
                json!({"id": call["id"], "error": {"code": -32000, "message": "No target"}}),
            )
            .await;
            browser_out
        });

        let reply = cdp
            .call("Page.navigate", json!({"url": "http://127.0.0.1:1/"}))
            .await
            .unwrap();
        assert_eq!(reply, json!({"frameId": "f"}));
        let methods: Vec<String> = cdp.take_events().map(|e| e.method).collect();
        assert_eq!(methods, ["Page.frameStartedLoading", "Page.loadEventFired"]);
        assert_eq!(
            cdp.next_event().await.unwrap().method,
            "Network.loadingFinished"
        );

        cdp.use_session("s1".into());
        let error = cdp.call("Page.enable", json!({})).await.unwrap_err();
        assert_eq!(error.to_string(), "Page.enable failed: No target");

        drop(browser.await.unwrap());
        assert!(matches!(cdp.next_event().await, Err(CdpError::Closed)));
    }

    #[tokio::test]
    async fn a_cancelled_read_keeps_what_it_read() {
        let (mut cdp, _browser_in, mut browser_out) = fake();
        browser_out
            .write_all(br#"{"method":"Page.loadEv"#)
            .await
            .unwrap();
        let waited =
            tokio::time::timeout(std::time::Duration::from_millis(20), cdp.next_event()).await;
        assert!(waited.is_err(), "half a message isn't an event");
        browser_out
            .write_all(b"entFired\",\"params\":{}}\0")
            .await
            .unwrap();
        assert_eq!(
            cdp.next_event().await.unwrap().method,
            "Page.loadEventFired"
        );
    }
}
