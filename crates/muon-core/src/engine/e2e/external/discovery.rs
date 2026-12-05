//! Agent discovery end to end (docs/external-agents.md §10): adding an agent
//! from a pasted URL, and files its card says it doesn't take.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::{RIVER, Sink, external_message, last_sent, setup, upload};
use crate::engine::e2e::bundled_extensions;
use crate::engine::{Engine, NewMessage};
use crate::protocol::{ExternalAuthStatus, MessageMode};

/// Serves a card that asks for an API key at the well-known path, and keeps
/// each request's head.
async fn card_server() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let heads: Arc<Mutex<Vec<String>>> = Arc::default();
    let (card_base, log) = (base.clone(), heads.clone());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            while !buffer.windows(4).any(|w| w == b"\r\n\r\n") {
                match socket.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buffer.extend_from_slice(&chunk[..n]),
                }
            }
            let head = String::from_utf8_lossy(&buffer).to_string();
            log.lock().unwrap().push(head.clone());
            let (status, body) = match head.starts_with("GET /.well-known/agent-card.json") {
                true => ("200 OK", card(&card_base).to_string()),
                false => ("404 Not Found", String::new()),
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
        }
    });
    (base, heads)
}

fn card(base: &str) -> Value {
    json!({
        "name": "River", "description": "Shopify's internal agent.", "version": "2.0.0",
        "provider": { "organization": "Shopify", "url": "https://shopify.com" },
        "supportedInterfaces": [{ "url": format!("{base}/a2a"), "protocolBinding": "JSONRPC", "protocolVersion": "1.0" }],
        "capabilities": { "streaming": true },
        "securitySchemes": { "key": { "apiKeySecurityScheme": { "location": "header", "name": "X-Api-Key" } } },
        "securityRequirements": [{ "schemes": { "key": { "list": [] } } }],
        "defaultInputModes": ["text/plain"], "defaultOutputModes": ["text/markdown"],
        "skills": [{ "id": "review", "name": "Review", "description": "Reviews code.", "tags": ["code"] }]
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn adds_an_agent_from_its_base_url_with_the_credential_its_card_asks_for() {
    let home = tempfile::tempdir().unwrap();
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Sink::default()),
    )
    .unwrap();
    let (base, heads) = card_server().await;

    let found = engine.discover_external_agent(&base).await.unwrap();
    assert_eq!(found.suggested_id, "river");
    assert_eq!(found.existing, None);
    assert_eq!(
        found.card.provider.as_ref().unwrap().organization,
        "Shopify"
    );
    assert_eq!(
        found.card.auth.needs.as_deref(),
        Some("an API key in the X-Api-Key header")
    );
    assert_eq!(
        found.card.endpoint.as_ref().unwrap().url,
        format!("{base}/a2a")
    );

    let card_url = found.card.card_url.clone();
    engine
        .add_external_agent(&card_url, "river", "River")
        .await
        .unwrap();
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(home.path().join("agents/river.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(file["agentCardUrl"], card_url);
    assert_eq!(
        file["auth"],
        json!({ "type": "apiKey", "location": "header", "name": "X-Api-Key" })
    );
    let again = engine.add_external_agent(&card_url, "river", "River").await;
    assert!(again.unwrap_err().to_string().contains("already exists"));

    let river = engine
        .external_agents(None)
        .into_iter()
        .find(|a| a.id == "river")
        .unwrap();
    assert_eq!(river.auth, ExternalAuthStatus::Missing);
    assert!(river.takes_token);
    assert_eq!(
        river.credential.as_deref(),
        Some("API key (X-Api-Key header)")
    );
    assert_eq!(river.description, "Shopify's internal agent.");
    assert_eq!(river.card.as_ref().unwrap().skills[0].name, "Review");

    // With the key saved, "Refresh card" sends it.
    engine
        .set_external_agent_token("river", Some("k-123"))
        .unwrap();
    engine.refresh_external_agent_card("river").await.unwrap();
    let last = heads
        .lock()
        .unwrap()
        .last()
        .cloned()
        .unwrap()
        .to_ascii_lowercase();
    assert!(last.contains("x-api-key: k-123"), "{last}");
    let found_again = engine.discover_external_agent(&base).await.unwrap();
    assert_eq!(found_again.existing.as_deref(), Some("river"));
}

/// Serves a card without auth whose endpoint is wherever `endpoint` says,
/// fresh on every read.
async fn moving_card_server(endpoint: Arc<Mutex<String>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            while !buffer.windows(4).any(|w| w == b"\r\n\r\n") {
                match socket.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buffer.extend_from_slice(&chunk[..n]),
                }
            }
            let mut body = card(&endpoint.lock().unwrap());
            body.as_object_mut().unwrap().remove("securityRequirements");
            let body = body.to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
        }
    });
    base
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_that_moves_the_endpoint_needs_the_users_ok() {
    let home = tempfile::tempdir().unwrap();
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Sink::default()),
    )
    .unwrap();
    let endpoint = Arc::new(Mutex::new(String::new()));
    let base = moving_card_server(endpoint.clone()).await;
    *endpoint.lock().unwrap() = base.clone();
    let found = engine.discover_external_agent(&base).await.unwrap();
    engine
        .add_external_agent(&found.card.card_url, "river", "River")
        .await
        .unwrap();
    engine.refresh_external_agent_card("river").await.unwrap();
    let card = |engine: &Engine| {
        let river = engine
            .external_agents(None)
            .into_iter()
            .find(|a| a.id == "river");
        river.unwrap().card.unwrap()
    };
    assert_eq!(card(&engine).moved_endpoint, None);

    // The card now points somewhere else: nothing goes there until accepted.
    let elsewhere = "http://127.0.0.1:9".to_owned();
    *endpoint.lock().unwrap() = elsewhere.clone();
    let refused = engine
        .refresh_external_agent_card("river")
        .await
        .unwrap_err();
    assert!(
        refused.to_string().contains("moved its endpoint"),
        "{refused}"
    );
    let moved = card(&engine);
    assert_eq!(moved.moved_endpoint, Some(format!("{elsewhere}/a2a")));
    assert!(
        moved
            .notes
            .iter()
            .any(|n| n.contains("Muon sends nothing there"))
    );

    engine.accept_external_agent_endpoint("river").unwrap();
    assert_eq!(card(&engine).moved_endpoint, None);
    engine.refresh_external_agent_card("river").await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn files_its_card_doesnt_accept_stay_behind() {
    let (engine, sink, _model, _received, thread, _dirs) = setup(false).await;
    engine
        .send_message(
            &thread,
            NewMessage {
                attachments: vec![
                    upload("notes.txt", b"remember the milk"),
                    upload("shot.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"),
                ],
                share_with: vec![RIVER.into()],
                ..NewMessage::new("@River read these", MessageMode::Steer)
            },
        )
        .unwrap();
    sink.wait_for("River's reply", 1, external_message).await;
    let (sent, skipped) = last_sent(&sink);
    assert_eq!(sent, ["artifact:attachments/notes.txt"]);
    assert_eq!(
        skipped,
        [(
            "artifact:attachments/shot.png".to_owned(),
            "River doesn't take image/png".to_owned()
        )]
    );
}
