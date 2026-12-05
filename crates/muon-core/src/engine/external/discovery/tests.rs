//! Discovery against a small in-process HTTP server: well-known and direct
//! card URLs, 0.3 cards, interface and streaming choices, the extended card,
//! HTTP caching, invalid cards, signatures and icons.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::signature::tests::TestKey;
use super::*;
use crate::protocol::{ExternalReplyStatus, SignatureState};

/// One request the server got.
#[derive(Debug, Clone)]
struct Request {
    method: String,
    path: String,
    /// Lowercased names.
    headers: HashMap<String, String>,
    body: Value,
}

struct Response {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

fn json_response(body: Value) -> Response {
    Response {
        status: 200,
        headers: vec![("Content-Type", "application/json".into())],
        body: body.to_string().into_bytes(),
    }
}

fn rpc_response(request: &Request, result: Value) -> Response {
    json_response(json!({ "jsonrpc": "2.0", "id": request.body["id"], "result": result }))
}

fn rpc_error(request: &Request, code: i64, message: &str) -> Response {
    json_response(json!({ "jsonrpc": "2.0", "id": request.body["id"],
        "error": { "code": code, "message": message } }))
}

type Route = Arc<dyn Fn(&Request) -> Response + Send + Sync>;

#[derive(Clone, Default)]
struct Server {
    base: String,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    log: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = Self {
            base: format!("http://{}", listener.local_addr().unwrap()),
            ..Self::default()
        };
        let serving = server.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let serving = serving.clone();
                tokio::spawn(async move { serving.serve(socket).await });
            }
        });
        server
    }

    /// Answer `"GET /path"` (or POST) with `route`.
    fn route(&self, key: &str, route: impl Fn(&Request) -> Response + Send + Sync + 'static) {
        self.routes
            .lock()
            .unwrap()
            .insert(key.into(), Arc::new(route));
    }

    fn card(&self, path: &str, card: Value) {
        self.route(&format!("GET {path}"), move |_| json_response(card.clone()));
    }

    fn requests(&self, key: &str) -> Vec<Request> {
        let log = self.log.lock().unwrap();
        log.iter()
            .filter(|r| format!("{} {}", r.method, r.path) == key)
            .cloned()
            .collect()
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    async fn serve(&self, mut socket: TcpStream) {
        let Some(request) = read(&mut socket).await else {
            return;
        };
        self.log.lock().unwrap().push(request.clone());
        let route = self
            .routes
            .lock()
            .unwrap()
            .get(&format!("{} {}", request.method, request.path))
            .cloned();
        let response = match route {
            Some(route) => route(&request),
            None => Response {
                status: 404,
                headers: Vec::new(),
                body: Vec::new(),
            },
        };
        let mut head = format!(
            "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
            response.status,
            response.body.len()
        );
        for (name, value) in &response.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        let _ = socket.write_all(head.as_bytes()).await;
        let _ = socket.write_all(&response.body).await;
        let _ = socket.flush().await;
    }
}

async fn read(socket: &mut TcpStream) -> Option<Request> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(i) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return None,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).to_string();
    let mut lines = head.lines();
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?.to_owned(), first.next()?.to_owned());
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let length: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    while buffer.len() < head_end + length {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return None,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
        }
    }
    Some(Request {
        method,
        path: target.split('?').next().unwrap_or_default().to_owned(),
        headers,
        body: serde_json::from_slice(&buffer[head_end..head_end + length]).unwrap_or(Value::Null),
    })
}

fn v1_card(base: &str) -> Value {
    json!({
        "name": "River", "description": "Shopify's internal agent.", "version": "1.0.0",
        "provider": { "organization": "Shopify", "url": "https://shopify.com" },
        "supportedInterfaces": [
            { "url": format!("{base}/grpc"), "protocolBinding": "GRPC", "protocolVersion": "1.0" },
            { "url": format!("{base}/a2a"), "protocolBinding": "JSONRPC", "protocolVersion": "1.0" }
        ],
        "capabilities": { "streaming": true },
        "defaultInputModes": ["text/plain"], "defaultOutputModes": ["text/markdown"],
        "skills": [{ "id": "review", "name": "Review", "description": "Reviews code. Thoroughly.",
            "tags": ["code"], "examples": ["Review the cart"] }]
    })
}

fn none() -> Credentials {
    Credentials::default()
}

fn bearer(token: &str) -> Credentials {
    Credentials {
        headers: vec![("Authorization".into(), format!("Bearer {token}"))],
        query: Vec::new(),
    }
}

fn parsed(record: &CachedCard) -> Card {
    record.effective().0.expect("a valid card")
}

#[tokio::test]
async fn finds_the_card_at_the_well_known_path_of_a_base_url() {
    let server = Server::start().await;
    server.card(WELL_KNOWN, v1_card(&server.base));
    let found = candidates(&server.base).unwrap();
    let record = refresh(&found, &none(), None, None, false).await.unwrap();
    assert_eq!(record.url, server.url(WELL_KNOWN));
    let endpoint = endpoint_for(&parsed(&record), None, &record.url).unwrap();
    assert_eq!(endpoint.url, server.url("/a2a"));
    assert_eq!(endpoint.dialect, Dialect::V1);
    assert!(endpoint.streaming);
    assert_eq!(endpoint.accepts, ["text/plain"]);

    let info = info(&record, None);
    assert_eq!(info.provider.as_ref().unwrap().organization, "Shopify");
    assert_eq!(info.endpoint.as_ref().unwrap().binding, "JSONRPC");
    assert_eq!(info.interfaces.len(), 2);
    assert_eq!(info.skills[0].examples, ["Review the cart"]);
    assert!(
        info.problems.is_empty() && info.notes.is_empty(),
        "{info:?}"
    );
    assert_eq!(
        skills_line(&parsed(&record)).as_deref(),
        Some("skills, from its card: \"Review (Reviews code), e.g. 'Review the cart'\"")
    );
}

#[tokio::test]
async fn reads_a_direct_card_url_and_falls_back_to_the_legacy_path() {
    let server = Server::start().await;
    server.card("/cards/river.json", v1_card(&server.base));
    let direct = candidates(&server.url("/cards/river.json")).unwrap();
    assert_eq!(direct, [server.url("/cards/river.json")]);
    assert!(refresh(&direct, &none(), None, None, false).await.is_ok());

    // An 0.2/0.3 agent at the legacy path, given its endpoint URL.
    server.card(
        LEGACY_WELL_KNOWN,
        json!({ "protocolVersion": "0.3.0", "name": "Old", "description": "d", "version": "1",
            "url": server.url("/rpc"), "capabilities": { "streaming": false },
            "defaultInputModes": ["text"], "defaultOutputModes": ["text"], "skills": [] }),
    );
    let found = candidates(&server.url("/rpc")).unwrap();
    assert_eq!(
        found.len(),
        3,
        "origin, under the path, then legacy: {found:?}"
    );
    let record = refresh(&found, &none(), None, None, false).await.unwrap();
    assert_eq!(record.url, server.url(LEGACY_WELL_KNOWN));
    let endpoint = endpoint_for(&parsed(&record), None, &record.url).unwrap();
    assert_eq!(
        (endpoint.dialect, endpoint.streaming),
        (Dialect::V03, false)
    );

    let empty = Server::start().await;
    let nothing = refresh(
        &candidates(&empty.url("/none/")).unwrap(),
        &none(),
        None,
        None,
        false,
    )
    .await
    .unwrap_err();
    assert!(
        nothing.starts_with("couldn't find its agent card: tried "),
        "{nothing}"
    );
    assert!(nothing.contains("(HTTP 404)"));
}

#[tokio::test]
async fn sends_message_without_streaming_when_the_card_says_so() {
    let server = Server::start().await;
    let mut card = v1_card(&server.base);
    card["capabilities"]["streaming"] = json!(false);
    card["supportedInterfaces"][1]["tenant"] = json!("acme");
    server.route("POST /a2a", |r| {
        rpc_response(
            r,
            json!({ "task": { "id": "t1", "contextId": "c1",
            "status": { "state": "TASK_STATE_COMPLETED" },
            "artifacts": [{ "artifactId": "a", "parts": [{ "text": "Looks good." }] }] } }),
        )
    });
    let endpoint = endpoint_for(&card::parse(&card).0.unwrap(), None, &server.base).unwrap();
    let (reply, learned) = ask(&endpoint).await;
    assert_eq!(reply.text, "Looks good.");
    assert!(learned.is_none());
    let sent = &server.requests("POST /a2a")[0];
    assert_eq!(sent.body["method"], "SendMessage");
    assert_eq!(sent.body["params"]["tenant"], "acme");
    assert_eq!(sent.headers["a2a-version"], "1.0");
}

#[tokio::test]
async fn asks_again_without_streaming_when_the_agent_refuses_to_stream() {
    let server = Server::start().await;
    server.route("POST /a2a", |r| match r.body["method"].as_str() {
        Some("SendStreamingMessage") => rpc_error(r, -32004, "Streaming is not supported"),
        _ => rpc_response(
            r,
            json!({ "message": { "messageId": "m", "role": "ROLE_AGENT", "parts": [{ "text": "Hi." }] } }),
        ),
    });
    let endpoint = endpoint_for(
        &card::parse(&v1_card(&server.base)).0.unwrap(),
        None,
        &server.base,
    )
    .unwrap();
    let (reply, learned) = ask(&endpoint).await;
    assert_eq!(reply.status, ExternalReplyStatus::Done);
    assert_eq!(reply.text, "Hi.");
    assert!(!learned.unwrap().streaming);
}

async fn ask(endpoint: &Endpoint) -> (a2a::Reply, Option<Endpoint>) {
    let message = a2a::Outgoing {
        context: None,
        files_note: None,
        text: "hi",
        text_kind: None,
        data: None,
        files: &[],
        context_id: None,
        task_id: None,
        metadata: json!({}),
    };
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    a2a::send(
        endpoint,
        &[],
        &message,
        deadline,
        &CancellationToken::new(),
        &mut |_| {},
    )
    .await
}

#[tokio::test]
async fn reads_the_extended_card_once_it_has_credentials() {
    let server = Server::start().await;
    let mut card = v1_card(&server.base);
    card["capabilities"]["extendedAgentCard"] = json!(true);
    server.card(WELL_KNOWN, card.clone());
    let mut extended = card.clone();
    extended["skills"].as_array_mut().unwrap().push(
        json!({ "id": "deploys", "name": "Deploys", "description": "Ships.", "tags": ["ops"] }),
    );
    server.route("POST /a2a", move |r| {
        match (r.body["method"].as_str(), r.headers.get("authorization")) {
            (Some("GetExtendedAgentCard"), Some(auth)) if auth == "Bearer t" => {
                rpc_response(r, extended.clone())
            }
            _ => rpc_error(r, -32007, "Authentication required"),
        }
    });
    let found = [server.url(WELL_KNOWN)];
    let public = refresh(&found, &none(), None, None, false).await.unwrap();
    let info_public = info(&public, None);
    assert_eq!(
        info_public.extended_card,
        ExtendedCardState::NeedsCredentials
    );
    assert_eq!(info_public.skills.len(), 1);

    let signed_in = refresh(&found, &bearer("t"), None, Some(public), true)
        .await
        .unwrap();
    let info_signed_in = info(&signed_in, None);
    assert_eq!(info_signed_in.extended_card, ExtendedCardState::Fetched);
    assert_eq!(info_signed_in.skills[1].name, "Deploys");

    let refused = refresh(&found, &bearer("wrong"), None, None, true)
        .await
        .unwrap();
    let info_refused = info(&refused, None);
    assert_eq!(info_refused.extended_card, ExtendedCardState::Failed);
    assert!(info_refused.notes[0].contains("Authentication required"));
}

#[tokio::test]
async fn revalidates_with_etags_and_falls_back_to_the_cache_offline() {
    let server = Server::start().await;
    let card = v1_card(&server.base);
    server.route(&format!("GET {WELL_KNOWN}"), move |r| {
        let cache = ("Cache-Control", "max-age=0".to_owned());
        if r.headers.get("if-none-match").map(String::as_str) == Some("\"v1\"") {
            return Response {
                status: 304,
                headers: vec![cache],
                body: Vec::new(),
            };
        }
        let mut response = json_response(card.clone());
        response
            .headers
            .extend([("ETag", "\"v1\"".to_owned()), cache]);
        response
    });
    let found = [server.url(WELL_KNOWN)];
    let first = refresh(&found, &none(), None, None, false).await.unwrap();
    assert_eq!((first.etag.as_deref(), first.max_age), (Some("\"v1\""), 0));

    let second = refresh(&found, &none(), None, Some(first.clone()), false)
        .await
        .unwrap();
    let gets = server.requests(&format!("GET {WELL_KNOWN}"));
    assert_eq!(gets.len(), 2);
    assert_eq!(gets[1].headers["if-none-match"], "\"v1\"");
    assert_eq!(second.card, first.card);
    assert!(second.fetched_at >= first.fetched_at);

    // Fresh for an hour: no request at all.
    let fresh = CachedCard {
        max_age: 3600,
        ..second.clone()
    };
    assert_eq!(
        refresh(&found, &none(), None, Some(fresh.clone()), false)
            .await
            .unwrap(),
        fresh
    );
    assert_eq!(server.requests(&format!("GET {WELL_KNOWN}")).len(), 2);

    // Unreachable: the last copy, marked stale.
    let dead = format!("http://127.0.0.1:{}{WELL_KNOWN}", free_port());
    let offline = CachedCard {
        url: dead.clone(),
        ..second
    };
    let stale = refresh(&[dead], &none(), None, Some(offline), false)
        .await
        .unwrap();
    assert!(stale.stale.is_some());
    assert_eq!(info(&stale, None).name, "River");
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
fn reads_cache_lifetimes() {
    let headers = |value: &str| {
        let mut map = HeaderMap::new();
        map.insert(CACHE_CONTROL, value.parse().unwrap());
        map
    };
    assert_eq!(lifetime(&HeaderMap::new()), DEFAULT_MAX_AGE);
    assert_eq!(lifetime(&headers("public, max-age=600")), 600);
    assert_eq!(lifetime(&headers("no-cache")), 0);
    assert_eq!(lifetime(&headers("no-store, max-age=600")), 0);
    assert_eq!(lifetime(&headers("max-age=99999999")), MAX_MAX_AGE);
}

#[tokio::test]
async fn explains_invalid_cards_field_by_field() {
    let server = Server::start().await;
    server.card(
        WELL_KNOWN,
        json!({ "description": "d", "supportedInterfaces": [{ "url": "ftp://x", "protocolBinding": "JSONRPC", "protocolVersion": "1.0" }] }),
    );
    server.route("GET /html.json", |_| Response {
        status: 200,
        headers: vec![("Content-Type", "text/html".into())],
        body: b"<html>".to_vec(),
    });
    let record = refresh(&[server.url(WELL_KNOWN)], &none(), None, None, false)
        .await
        .unwrap();
    let info = info(&record, None);
    assert_eq!(
        info.notes[0],
        "Muon can't use this card: name is required; supportedInterfaces names no endpoint Muon can use."
    );
    let paths: Vec<&str> = info.problems.iter().map(|p| p.path.as_str()).collect();
    assert!(paths.contains(&"supportedInterfaces[0].url"));
    assert!(paths.contains(&"skills") && paths.contains(&"capabilities"));

    let html = refresh(&[server.url("/html.json")], &none(), None, None, false)
        .await
        .unwrap_err();
    assert!(html.ends_with("(it isn't JSON)"), "{html}");
}

#[tokio::test]
async fn checks_signatures_against_the_key_set_it_names() {
    let server = Server::start().await;
    let key = TestKey::es256();
    let jwks = json!({ "keys": [key.jwk("k1")] });
    server.route("GET /jwks.json", move |_| json_response(jwks.clone()));
    let card = v1_card(&server.base);
    let signed = key.sign(&card, "k1", &server.url("/jwks.json"));
    server.card("/signed.json", signed.clone());
    let mut tampered = signed.clone();
    tampered["name"] = json!("Rivers");
    server.card("/tampered.json", tampered);
    server.card(
        "/lost-key.json",
        key.sign(&card, "k1", &server.url("/missing.json")),
    );
    server.card("/unsigned.json", card);

    let state = |path: &'static str| {
        let url = server.url(path);
        async move {
            refresh(&[url], &none(), None, None, false)
                .await
                .unwrap()
                .signature
        }
    };
    let verified = state("/signed.json").await;
    assert_eq!(verified.state, SignatureState::Verified);
    assert!(
        verified
            .detail
            .unwrap()
            .starts_with("Signed with k1 from 127.0.0.1:")
    );
    assert_eq!(state("/tampered.json").await.state, SignatureState::Invalid);
    let lost = state("/lost-key.json").await;
    assert_eq!(lost.state, SignatureState::Unverified);
    assert_eq!(
        lost.detail.as_deref(),
        Some("its key couldn't be fetched: HTTP 404")
    );
    assert_eq!(
        state("/unsigned.json").await.state,
        SignatureState::Unsigned
    );
}

#[tokio::test]
async fn keeps_the_icon_as_a_small_data_url() {
    let server = Server::start().await;
    let mut card = v1_card(&server.base);
    card["iconUrl"] = json!(server.url("/icon.png"));
    server.card(WELL_KNOWN, card.clone());
    server.route("GET /icon.png", |_| Response {
        status: 200,
        headers: vec![("Content-Type", "image/png".into())],
        body: b"\x89PNG\r\n\x1a\nrest".to_vec(),
    });
    let found = [server.url(WELL_KNOWN)];
    let record = refresh(&found, &none(), None, None, false).await.unwrap();
    assert!(
        record
            .icon
            .as_deref()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    // Read once: a refresh of the same card doesn't fetch it again.
    refresh(&found, &none(), None, Some(record), true)
        .await
        .unwrap();
    assert_eq!(server.requests("GET /icon.png").len(), 1);

    card["iconUrl"] = json!(server.url("/huge.png"));
    server.card(WELL_KNOWN, card);
    server.route("GET /huge.png", |_| Response {
        status: 200,
        headers: vec![("Content-Type", "image/png".into())],
        body: vec![0x89; icon::MAX_ICON_BYTES + 1],
    });
    let record = refresh(&found, &none(), None, None, false).await.unwrap();
    assert_eq!(record.icon, None);
    assert_eq!(record.icon_url, Some(server.url("/huge.png")));
}

#[test]
fn makes_candidates_from_what_the_user_pastes() {
    assert_eq!(
        candidates("river.example.com").unwrap(),
        [
            "https://river.example.com/.well-known/agent-card.json",
            "https://river.example.com/.well-known/agent.json"
        ]
    );
    assert_eq!(
        candidates("https://h/agents/river/").unwrap()[1],
        "https://h/agents/river/.well-known/agent-card.json"
    );
    assert_eq!(
        candidates("http://h/x/card.json?v=2").unwrap(),
        ["http://h/x/card.json?v=2"]
    );
    assert!(candidates("ftp://h").is_err());
}

#[test]
fn suggests_a_free_id() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("river.json"), "{}").unwrap();
    assert_eq!(free_id("River", &[], dir.path()), "river-2");
    assert_eq!(
        free_id("Code Review Bot!", &[], dir.path()),
        "code-review-bot"
    );
    assert_eq!(free_id("???", &[], dir.path()), "agent");
}
