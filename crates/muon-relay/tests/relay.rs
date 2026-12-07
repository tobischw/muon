//! A relay on localhost, with hosts and clients made of plain WebSockets:
//! who may register, how clients are joined to hosts, and the limits.

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures::{SinkExt, StreamExt};
use muon_relay::{Config, Limits, Relay};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{Instant, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

const PATIENCE: Duration = Duration::from_secs(10);

/// A relay on localhost; its base URL.
async fn relay(limits: Limits) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("ws://{}", listener.local_addr().unwrap());
    let mut config = Config::new(&base).unwrap();
    config.limits = limits;
    tokio::spawn(Relay::new(config).serve(listener, None));
    base
}

type Ws = WebSocketStream<TcpStream>;

/// A WebSocket to `url`, offering Chamber's subprotocol when `chamber`.
async fn dial(url: &str, chamber: bool) -> Result<Ws, WsError> {
    let mut request = url.into_client_request().unwrap();
    if chamber {
        request.headers_mut().insert(
            "Sec-WebSocket-Protocol",
            HeaderValue::from_static("chamber.0"),
        );
    }
    let address = url.trim_start_matches("ws://").split('/').next().unwrap();
    let tcp = TcpStream::connect(address).await.unwrap();
    let (socket, response) = tokio_tungstenite::client_async(request, tcp).await?;
    if chamber {
        assert_eq!(response.headers()["Sec-WebSocket-Protocol"], "chamber.0");
    }
    Ok(socket)
}

/// The HTTP status a refused upgrade answered with.
fn refused_with(result: Result<Ws, WsError>) -> u16 {
    match result {
        Err(WsError::Http(response)) => response.status().as_u16(),
        Err(other) => panic!("refused another way: {other}"),
        Ok(_) => panic!("it should have been refused"),
    }
}

/// A host key, signing the way muon-chamber does.
struct HostKey(Ed25519KeyPair);

impl HostKey {
    fn new() -> Self {
        let mut seed = [0u8; 32];
        aws_lc_rs::rand::fill(&mut seed).unwrap();
        Self(Ed25519KeyPair::from_seed_unchecked(&seed).unwrap())
    }

    /// `{ key, sig }` over `origin || signed`, signed by `signer`'s key.
    fn proof_by(&self, signer: &HostKey, origin: &str, signed: &[u8]) -> Message {
        let mut message = b"chamber-sig:relay-register:".to_vec();
        message.extend_from_slice(origin.as_bytes());
        message.extend_from_slice(signed);
        let key = URL_SAFE_NO_PAD.encode(self.0.public_key().as_ref());
        let sig = URL_SAFE_NO_PAD.encode(signer.0.sign(&message).as_ref());
        Message::text(json!({ "key": key, "sig": sig }).to_string())
    }

    fn proof(&self, origin: &str, signed: &[u8]) -> Message {
        self.proof_by(self, origin, signed)
    }

    /// Register at `base`; the control socket and the host id.
    async fn register(&self, base: &str) -> (Ws, String) {
        let mut control = dial(&format!("{base}/h"), false).await.unwrap();
        let challenge = challenge_of(&mut control).await;
        control.send(self.proof(base, &challenge)).await.unwrap();
        let ok = text(&mut control).await;
        assert_eq!(ok["ok"], true, "{ok}");
        let id = ok["hostId"].as_str().unwrap().to_owned();
        (control, id)
    }

    /// Accept connection `id`, as the host does on "incoming".
    async fn accept(&self, base: &str, id: &str) -> Ws {
        let mut socket = dial(&format!("{base}/a/{id}"), false).await.unwrap();
        socket.send(self.proof(base, id.as_bytes())).await.unwrap();
        socket
    }
}

async fn challenge_of(control: &mut Ws) -> Vec<u8> {
    let challenge = text(control).await;
    let bytes = URL_SAFE_NO_PAD
        .decode(challenge["challenge"].as_str().unwrap())
        .unwrap();
    assert_eq!(bytes.len(), 32);
    bytes
}

/// The next text message, as JSON.
async fn text<S: AsyncRead + AsyncWrite + Unpin>(socket: &mut WebSocketStream<S>) -> Value {
    loop {
        match timeout(PATIENCE, socket.next())
            .await
            .expect("a message in time")
        {
            Some(Ok(Message::Text(text))) => return serde_json::from_str(&text).unwrap(),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            other => panic!("expected text, got {other:?}"),
        }
    }
}

/// The next binary message.
async fn binary(socket: &mut Ws) -> Vec<u8> {
    loop {
        match timeout(PATIENCE, socket.next())
            .await
            .expect("a message in time")
        {
            Some(Ok(Message::Binary(bytes))) => return bytes.to_vec(),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            other => panic!("expected binary, got {other:?}"),
        }
    }
}

/// The close code the socket ends with.
async fn closed(socket: &mut Ws) -> u16 {
    loop {
        match timeout(PATIENCE, socket.next())
            .await
            .expect("closed in time")
        {
            Some(Ok(Message::Close(Some(frame)))) => return frame.code.into(),
            Some(Ok(Message::Close(None))) | None | Some(Err(_)) => return 1006,
            Some(Ok(_)) => {}
        }
    }
}

/// The connection id the relay tells a host about.
async fn incoming(control: &mut Ws) -> String {
    let told = text(control).await;
    told["incoming"].as_str().unwrap().to_owned()
}

/// A client joined to `host` through `base`: the client's socket and the host's.
async fn joined(base: &str, key: &HostKey, control: &mut Ws, id: &str) -> (Ws, Ws) {
    let client = dial(&format!("{base}/c/{id}"), true).await.unwrap();
    let connection = incoming(control).await;
    let host = key.accept(base, &connection).await;
    (client, host)
}

#[tokio::test]
async fn registering_needs_the_host_keys_signature_over_the_challenge() {
    let base = relay(Limits::default()).await;
    let key = HostKey::new();
    let (_control, id) = key.register(&base).await;
    assert!(id.starts_with("h_") && id.len() == 28, "{id}");

    // Someone else's signature, presented with this host's key.
    let impostor = HostKey::new();
    let mut control = dial(&format!("{base}/h"), false).await.unwrap();
    let challenge = challenge_of(&mut control).await;
    control
        .send(key.proof_by(&impostor, &base, &challenge))
        .await
        .unwrap();
    assert_eq!(closed(&mut control).await, 4001);

    // A signature for another relay's origin.
    let mut control = dial(&format!("{base}/h"), false).await.unwrap();
    let challenge = challenge_of(&mut control).await;
    let elsewhere = key.proof("wss://relay.example.org", &challenge);
    control.send(elsewhere).await.unwrap();
    assert_eq!(closed(&mut control).await, 4001);
}

#[tokio::test]
async fn a_replayed_answer_to_an_old_challenge_fails() {
    let base = relay(Limits::default()).await;
    let key = HostKey::new();
    let mut first = dial(&format!("{base}/h"), false).await.unwrap();
    let challenge = challenge_of(&mut first).await;
    let answer = key.proof(&base, &challenge);
    first.send(answer.clone()).await.unwrap();
    assert_eq!(text(&mut first).await["ok"], true);

    // Someone who saw that answer replays it on a connection of their own.
    let mut replay = dial(&format!("{base}/h"), false).await.unwrap();
    let fresh = challenge_of(&mut replay).await;
    assert_ne!(fresh, challenge, "every connection gets its own challenge");
    replay.send(answer).await.unwrap();
    assert_eq!(closed(&mut replay).await, 4001);
}

#[tokio::test]
async fn a_client_is_joined_to_its_host_and_bytes_pass_unchanged() {
    let base = relay(Limits::default()).await;
    let key = HostKey::new();
    let (mut control, id) = key.register(&base).await;
    let (mut client, mut host) = joined(&base, &key, &mut control, &id).await;

    client.send(Message::binary(vec![1, 2, 3])).await.unwrap();
    assert_eq!(binary(&mut host).await, vec![1, 2, 3]);
    let large: Vec<u8> = (0..65_535u32).map(|i| (i % 251) as u8).collect();
    host.send(Message::binary(large.clone())).await.unwrap();
    assert_eq!(binary(&mut client).await, large);

    // The host's close code reaches the client: here, turned away (4004).
    host.close(Some(tokio_tungstenite::tungstenite::protocol::CloseFrame {
        code: 4004.into(),
        reason: "denied".into(),
    }))
    .await
    .unwrap();
    assert_eq!(closed(&mut client).await, 4004);
}

#[tokio::test]
async fn only_the_host_itself_can_accept_its_connections() {
    let limits = Limits {
        answer_within: Duration::from_millis(500),
        ..Limits::default()
    };
    let base = relay(limits).await;
    let key = HostKey::new();
    let (mut control, id) = key.register(&base).await;
    assert_eq!(
        refused_with(dial(&format!("{base}/c/h_aaaaaaaaaaaaaaaaaaaaaaaaaa"), true).await),
        404
    );
    assert_eq!(
        refused_with(dial(&format!("{base}/a/c_aaaaaaaaaaaaaaaa"), false).await),
        404
    );

    let mut client = dial(&format!("{base}/c/{id}"), true).await.unwrap();
    let connection = incoming(&mut control).await;
    let impostor = HostKey::new();
    let mut taken = impostor.accept(&base, &connection).await;
    assert_eq!(closed(&mut taken).await, 4001);
    // Nobody accepted it, so the client is let go.
    assert_eq!(closed(&mut client).await, 1013);
}

#[tokio::test]
async fn a_newer_registration_for_the_same_host_takes_over() {
    let base = relay(Limits::default()).await;
    let key = HostKey::new();
    let (mut older, id) = key.register(&base).await;
    let (mut newer, again) = key.register(&base).await;
    assert_eq!(id, again);
    assert_eq!(closed(&mut older).await, 4009);
    let (_client, _host) = joined(&base, &key, &mut newer, &id).await;
}

#[tokio::test]
async fn connections_per_host_and_waiting_connections_per_address_are_limited() {
    let limits = Limits {
        connections_per_host: 2,
        pending_per_ip: 1,
        ..Limits::default()
    };
    let base = relay(limits).await;
    let key = HostKey::new();
    let (mut control, id) = key.register(&base).await;

    // One waiting connection from this address at a time.
    let _waiting = dial(&format!("{base}/c/{id}"), true).await.unwrap();
    let connection = incoming(&mut control).await;
    assert_eq!(
        refused_with(dial(&format!("{base}/c/{id}"), true).await),
        429
    );
    // Accepted, it no longer waits, so another may.
    let _host = key.accept(&base, &connection).await;
    let joined_too = async {
        loop {
            match dial(&format!("{base}/c/{id}"), true).await {
                Ok(socket) => return socket,
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
    };
    let _second = timeout(PATIENCE, joined_too).await.unwrap();
    let connection = incoming(&mut control).await;
    let _host_too = key.accept(&base, &connection).await;

    // Two connections are this host's limit.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        refused_with(dial(&format!("{base}/c/{id}"), true).await),
        429
    );
}

#[tokio::test]
async fn a_quiet_connection_is_closed() {
    let limits = Limits {
        idle: Duration::from_millis(300),
        ..Limits::default()
    };
    let base = relay(limits).await;
    let key = HostKey::new();
    let (mut control, id) = key.register(&base).await;
    let (mut client, mut host) = joined(&base, &key, &mut control, &id).await;
    let started = Instant::now();
    assert_eq!(closed(&mut client).await, 1001);
    assert_eq!(closed(&mut host).await, 1001);
    assert!(started.elapsed() >= Duration::from_millis(250));
}

#[tokio::test]
async fn a_host_over_its_bytes_per_minute_is_slowed_down() {
    let limits = Limits {
        bytes_per_minute: 60_000,
        ..Limits::default()
    };
    let base = relay(limits).await;
    let key = HostKey::new();
    let (mut control, id) = key.register(&base).await;
    let (mut client, mut host) = joined(&base, &key, &mut control, &id).await;

    let started = Instant::now();
    host.send(Message::binary(vec![0u8; 60_000])).await.unwrap();
    binary(&mut client).await;
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "a minute's worth passes at once"
    );
    // 1 000 bytes a second from here on.
    client
        .send(Message::binary(vec![0u8; 1_000]))
        .await
        .unwrap();
    binary(&mut host).await;
    assert!(
        started.elapsed() >= Duration::from_millis(900),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_relay_serves_tls_itself() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tls");
    let acceptor = muon_relay::tls::acceptor(&dir.join("cert.pem"), &dir.join("key.pem")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = Config::new(&format!("wss://localhost:{port}")).unwrap();
    tokio::spawn(Relay::new(config).serve(listener, Some(acceptor)));

    // A client that trusts the test certificate, and nothing else.
    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::pem::PemObject;
    let mut roots = rustls::RootCertStore::empty();
    for cert in CertificateDer::pem_file_iter(dir.join("cert.pem")).unwrap() {
        roots.add(cert.unwrap()).unwrap();
    }
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
    let tls = tokio_rustls::TlsConnector::from(Arc::new(client))
        .connect(name, tcp)
        .await
        .unwrap();
    let request = format!("wss://localhost:{port}/h")
        .into_client_request()
        .unwrap();
    let (mut control, _) = tokio_tungstenite::client_async(request, tls).await.unwrap();
    let challenge = text(&mut control).await;
    assert!(challenge["challenge"].is_string(), "{challenge}");
}
