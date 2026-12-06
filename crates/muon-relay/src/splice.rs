//! Joining a client's socket to its host's (docs/multiplayer/protocol.md
//! §12.9): every binary message passes unchanged, one Noise message each,
//! so the session inside stays end to end. The relay reads nothing in
//! them; it only counts their size against the host's budget.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::stream::SplitSink;
use futures::{SinkExt, StreamExt};
use tokio::time::{Instant, sleep, sleep_until};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use crate::Socket;
use crate::limits::ByteBudget;

type Sink = SplitSink<Socket, Message>;

/// Pass messages between `client` and `host` until either closes, goes
/// quiet for `idle`, or breaks the rules. A close frame (with the host's
/// close code, like 4004 for someone turned away) is passed on too.
pub async fn splice(client: Socket, host: Socket, budget: Arc<Mutex<ByteBudget>>, idle: Duration) {
    let (mut client_tx, mut client_rx) = client.split();
    let (mut host_tx, mut host_rx) = host.split();
    let mut heard = Instant::now();
    loop {
        let (message, to_host) = tokio::select! {
            message = client_rx.next() => (message, true),
            message = host_rx.next() => (message, false),
            () = sleep_until(heard + idle) => {
                close(&mut client_tx, CloseCode::Away, "Idle").await;
                close(&mut host_tx, CloseCode::Away, "Idle").await;
                return;
            }
        };
        heard = Instant::now();
        let (to, from) = if to_host {
            (&mut host_tx, &mut client_tx)
        } else {
            (&mut client_tx, &mut host_tx)
        };
        match message {
            Some(Ok(Message::Binary(bytes))) => {
                let wait = budget.lock().expect("budget lock").spend(bytes.len());
                if !wait.is_zero() {
                    sleep(wait).await;
                }
                if to.send(Message::Binary(bytes)).await.is_err() {
                    close(from, CloseCode::Away, "The other end dropped").await;
                    return;
                }
            }
            Some(Ok(Message::Close(frame))) => {
                let _ = to.send(Message::Close(frame)).await;
                return;
            }
            // Chamber never sends text (§3.4).
            Some(Ok(Message::Text(_))) => {
                close(to, CloseCode::Unsupported, "Text frames aren't Chamber").await;
                close(from, CloseCode::Unsupported, "Text frames aren't Chamber").await;
                return;
            }
            // Pings and pongs stay on their own hop.
            Some(Ok(_)) => {}
            Some(Err(_)) | None => {
                close(to, CloseCode::Away, "The other end dropped").await;
                return;
            }
        }
    }
}

async fn close(sink: &mut Sink, code: CloseCode, reason: &str) {
    let frame = CloseFrame {
        code,
        reason: reason.into(),
    };
    let _ = sink.send(Message::Close(Some(frame))).await;
}
