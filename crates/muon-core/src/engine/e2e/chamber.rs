//! Shared projects on a Chamber host (docs/multiplayer/plan.md WP2): a host
//! with a scripted model, people joining it with invites, and what each of
//! them receives.
//!
//! Most sessions are in-memory pairs: the session layer (WP1) has its own
//! tests, and these are about what the host does with a session once it's
//! authenticated. One test runs the whole way over a localhost WebSocket.

use std::collections::VecDeque;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use bytes::Bytes;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::{git, reply, tool_use, use_model};
use crate::chamber::client::{Target, connect};
use crate::chamber::host::ChamberHost;
use crate::chamber::invites::{InviteProject, Terms};
use crate::chamber::keys::KeyPair;
use crate::chamber::keys::KeyRole;
use crate::chamber::members::{Members, verification_code};
use crate::chamber::noise::Expect;
use crate::chamber::session::{NoiseSession, SessionClosed, close};
use crate::chamber::stored_keys;
use crate::chamber::{BlobPurpose, Directory, Incoming, Message, PublicKey, Session};
use crate::protocol::{AgentStatus, PermissionMode, Project, ProjectPolicy, Role, TurnMode};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};
use crate::runners::{Command, Host};
use crate::store::Store;

const PATIENCE: Duration = Duration::from_secs(20);

// ---- The harness, shared with chamber_security.rs ----------------------------

/// What the host said to a client.
#[derive(Debug, Clone)]
pub(super) enum Said {
    Message(Value),
    Blob(Bytes),
    Closed(u16),
}

/// The host's end of an in-memory session.
struct HostEnd {
    peer: PublicKey,
    hash: [u8; 32],
    from_client: mpsc::UnboundedReceiver<Incoming>,
    to_client: mpsc::UnboundedSender<Said>,
}

#[async_trait]
impl Session for HostEnd {
    fn peer(&self) -> &PublicKey {
        &self.peer
    }

    fn handshake_hash(&self) -> [u8; 32] {
        self.hash
    }

    async fn send(&mut self, message: &Message) -> Result<()> {
        self.to_client
            .send(Said::Message(message.clone()))
            .map_err(|_| anyhow!("closed"))
    }

    async fn send_blob(&mut self, _: u32, _: BlobPurpose, bytes: &[u8]) -> Result<()> {
        self.to_client
            .send(Said::Blob(Bytes::copy_from_slice(bytes)))
            .map_err(|_| anyhow!("closed"))
    }

    async fn recv(&mut self) -> Result<Incoming> {
        self.from_client
            .recv()
            .await
            .ok_or_else(|| anyhow!("closed"))
    }

    async fn close(&mut self, code: u16) -> Result<()> {
        let _ = self.to_client.send(Said::Closed(code));
        Ok(())
    }
}

/// One person's device, connected to the host.
pub(super) struct Client {
    pub key: Arc<KeyPair>,
    pub hash: [u8; 32],
    pub welcome: Value,
    to_host: mpsc::UnboundedSender<Incoming>,
    from_host: mpsc::UnboundedReceiver<Said>,
    /// What arrived while waiting for something else.
    unread: VecDeque<Said>,
    next_id: u64,
}

impl Client {
    /// Connect the device with `key`, from `ip`, and read the welcome.
    pub async fn connect(host: &Arc<ChamberHost>, key: Arc<KeyPair>, ip: IpAddr) -> Self {
        let mut client = Self::open(host, key, ip);
        client.welcome = client.wait_for("welcome", |m| m["t"] == "welcome").await;
        client
    }

    /// Connect the device with `key`, from `ip`, without waiting for anything.
    pub fn open(host: &Arc<ChamberHost>, key: Arc<KeyPair>, ip: IpAddr) -> Self {
        let (to_host, from_client) = mpsc::unbounded_channel();
        let (to_client, from_host) = mpsc::unbounded_channel();
        let mut hash = [0u8; 32];
        aws_lc_rs::rand::fill(&mut hash).unwrap();
        let end = HostEnd {
            peer: *key.public(),
            hash,
            from_client,
            to_client,
        };
        tokio::spawn(host.clone().serve(Box::new(end), Some(ip)));
        Self {
            key,
            hash,
            welcome: Value::Null,
            to_host,
            from_host,
            unread: VecDeque::new(),
            next_id: 1,
        }
    }

    pub fn device(&self) -> String {
        self.key.public().device_id()
    }

    pub fn member(&self) -> String {
        self.welcome["you"]["member"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    pub fn send(&self, message: Value) {
        let _ = self.to_host.send(Incoming::Message(message));
    }

    /// Send `bytes` as blob `id`, whole, as a session hands it on.
    pub fn send_blob(&self, id: u32, purpose: BlobPurpose, bytes: &[u8]) {
        let bytes = Bytes::copy_from_slice(bytes);
        let _ = self.to_host.send(Incoming::Blob { id, purpose, bytes });
    }

    async fn next(&mut self) -> Option<Said> {
        if let Some(said) = self.unread.pop_front() {
            return Some(said);
        }
        tokio::time::timeout(PATIENCE, self.from_host.recv())
            .await
            .ok()
            .flatten()
    }

    /// The next message matching `found`, keeping the others for later.
    pub async fn wait_for(&mut self, what: &str, found: impl Fn(&Value) -> bool) -> Value {
        let mut skipped = VecDeque::new();
        loop {
            match self.next().await {
                Some(Said::Message(message)) if found(&message) => {
                    skipped.append(&mut self.unread);
                    self.unread = skipped;
                    return message;
                }
                Some(said) => skipped.push_back(said),
                None => panic!("timed out waiting for {what}; got {skipped:#?}"),
            }
        }
    }

    /// Send a request and wait for its answer: `Ok(value)` for a result,
    /// `Err(error message)` for an error.
    pub async fn request(&mut self, mut message: Value) -> Result<Value, Value> {
        let id = self.next_id;
        self.next_id += 1;
        message["id"] = json!(id);
        self.send(message);
        let answer = self
            .wait_for("an answer", |m| {
                m["id"] == id && (m["t"] == "result" || m["t"] == "error")
            })
            .await;
        match answer["t"].as_str() {
            Some("result") => Ok(answer["value"].clone()),
            _ => Err(answer),
        }
    }

    pub async fn call(&mut self, cmd: Value) -> Result<Value, Value> {
        self.request(json!({ "t": "call", "cmd": cmd })).await
    }

    /// The error code of a call that must fail.
    pub async fn refused(&mut self, cmd: Value) -> String {
        match self.call(cmd.clone()).await {
            Ok(value) => panic!("{cmd} wasn't refused: {value}"),
            Err(error) => error["code"].as_str().unwrap_or_default().to_owned(),
        }
    }

    /// Subscribe from `after`; answers the recorded items and `live`'s `n`.
    pub async fn subscribe(&mut self, after: u64) -> (Vec<Value>, u64) {
        self.request(json!({ "t": "subscribe", "after": after }))
            .await
            .expect("subscribed");
        let mut items = Vec::new();
        loop {
            let message = self
                .wait_for("stream items", |m| {
                    matches!(
                        m["t"].as_str(),
                        Some("event" | "project" | "live" | "reset")
                    )
                })
                .await;
            match message["t"].as_str() {
                Some("live") => return (items, message["n"].as_u64().unwrap()),
                Some("reset") => return (vec![message], 0),
                _ => items.push(message),
            }
        }
    }

    /// Everything that arrived so far, without waiting.
    pub fn drain(&mut self) -> Vec<Said> {
        let mut out: Vec<Said> = self.unread.drain(..).collect();
        while let Ok(said) = self.from_host.try_recv() {
            out.push(said);
        }
        out
    }

    /// Wait until the host closes the session; answers the close code.
    pub async fn closed(&mut self) -> u16 {
        loop {
            match self.next().await {
                Some(Said::Closed(code)) => return code,
                Some(_) => {}
                None => panic!("the session stayed open"),
            }
        }
    }
}

/// A host on a scripted model, with two projects shared in `host` mode.
pub(super) struct Setup {
    pub home: tempfile::TempDir,
    _repos: Vec<tempfile::TempDir>,
    pub host: Arc<Host>,
    pub chamber: Arc<ChamberHost>,
    pub shop: Project,
    pub blog: Project,
}

const QUIET: &str = r#"{ "context.projectContext": false }"#;

pub(super) fn ip(last: u8) -> IpAddr {
    IpAddr::from([10, 0, 0, last])
}

impl Setup {
    pub async fn new(model: Arc<dyn Provider>) -> Self {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("settings.json"), QUIET).unwrap();
        let host = Host::open(home.path().to_path_buf(), super::bundled_extensions()).unwrap();
        use_model(host.engine(), model);
        let (shop_repo, shop) = project(&host, "shop").await;
        let (blog_repo, blog) = project(&host, "blog").await;
        let chamber = host.chamber().clone();
        let policy = ProjectPolicy {
            turns: TurnMode::Host,
            ..ProjectPolicy::default()
        };
        chamber.share(&shop.id, policy.clone()).unwrap();
        chamber.share(&blog.id, policy).unwrap();
        Self {
            home,
            _repos: vec![shop_repo, blog_repo],
            host,
            chamber,
            shop,
            blog,
        }
    }

    /// An invite link for `project` with `role`, made by the owner.
    pub async fn invite(&self, project: &Project, role: Role, label: &str) -> String {
        let made = self
            .chamber
            .call_as_owner(Command::CreateInvite {
                project: project.id.clone(),
                role,
                label: label.into(),
                expires_in: None,
                uses: None,
                admit: None,
                member: None,
            })
            .await
            .unwrap();
        made["link"].as_str().unwrap().to_owned()
    }

    /// Someone new joins `project` as `role`: redeem, compare codes, admitted.
    pub async fn join(&self, project: &Project, role: Role, label: &str, from: IpAddr) -> Client {
        let link = self.invite(project, role, label).await;
        let key = Arc::new(KeyPair::generate().unwrap());
        let mut client = Client::connect(&self.chamber, key, from).await;
        assert_eq!(client.welcome["you"]["status"], "stranger");
        let waiting = client
            .request(json!({ "t": "redeem", "invite": link, "name": label }))
            .await
            .unwrap();
        assert_eq!(waiting["status"], "waiting");
        // The owner admits only once the joiner's code matches theirs.
        assert_eq!(waiting["code"], verification_code(&client.hash));
        self.chamber
            .call_as_owner(Command::Admit {
                device: client.device(),
            })
            .await
            .unwrap();
        let admitted = client.wait_for("admitted", |m| m["t"] == "admitted").await;
        client.welcome["you"]["member"] = admitted["member"].clone();
        client
    }

    /// Start a thread in `project` as the owner, on the host.
    pub async fn start(&self, project: &Project, prompt: &str, mode: PermissionMode) -> String {
        let thread = self
            .chamber
            .call_as_owner(Command::CreateThread {
                project_id: project.id.clone(),
                prompt: prompt.into(),
                options: crate::protocol::AgentOptions {
                    model: "test".into(),
                    effort: crate::protocol::Effort::Low,
                    mode,
                },
                attachments: Vec::new(),
                share_with: Vec::new(),
                focus_file: None,
                base: None,
            })
            .await
            .unwrap();
        thread.as_str().unwrap().to_owned()
    }

    /// Wait until the host's engine says `thread` is idle.
    pub async fn wait_idle(&self, thread: &str) {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            let idle = self.host.engine().snapshot().iter().any(|e| {
                e.agent_id == thread
                    && matches!(
                        &e.event,
                        crate::protocol::AgentEvent::Status {
                            status: AgentStatus::Idle,
                            ..
                        }
                    )
            });
            if idle {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "{thread} never went idle"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

async fn project(host: &Host, name: &str) -> (tempfile::TempDir, Project) {
    let repo = tempfile::Builder::new().prefix(name).tempdir().unwrap();
    init_repo(repo.path()).await;
    let project = host
        .engine()
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    (repo, project)
}

pub(super) async fn init_repo(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]).await;
    git(dir, &["config", "user.email", "t@example.com"]).await;
    git(dir, &["config", "user.name", "t"]).await;
    std::fs::write(dir.join("README.md"), "hello\n").unwrap();
    std::fs::write(dir.join(".env"), "DATABASE_PASSWORD=hunter2\n").unwrap();
    git(dir, &["add", "-A"]).await;
    git(dir, &["commit", "-qm", "init"]).await;
}

/// Answers each prompt with a command that prints it, then "Done."; a
/// prompt starting with `ask:` runs a command that needs approval.
pub(super) struct Echoes;

fn prompt_of(request: &ModelRequest) -> String {
    let first = &request.messages[0]["content"];
    let text = match first {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };
    fenced(&text).unwrap_or(text)
}

/// The text of the last fenced message in `text`: what's between the two
/// lines its header names (`engine/multiplayer/fence.rs`). A project with
/// more than one member fences every message and adds a roster note.
fn fenced(text: &str) -> Option<String> {
    const MARKED: &str = "between the two lines marked ";
    let start = text.rfind(MARKED)? + MARKED.len();
    let rest = &text[start..];
    let boundary = rest.split(['.', '\n']).next()?;
    let mut lines = rest.lines().skip_while(|line| *line != boundary).skip(1);
    let inside: Vec<&str> = lines
        .by_ref()
        .take_while(|line| *line != boundary)
        .collect();
    Some(inside.join("\n"))
}

#[async_trait]
impl Provider for Echoes {
    async fn stream(
        &self,
        request: &ModelRequest,
        _: &mut (dyn FnMut(StreamEvent) + Send),
        _: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let replied = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        if replied > 0 {
            return Ok(reply(
                vec![json!({ "type": "text", "text": "Done." })],
                StopReason::EndTurn,
            ));
        }
        let prompt = prompt_of(request);
        let command = match prompt.strip_prefix("ask:") {
            Some(rest) => format!("touch deployed.txt && echo {}", rest.trim()),
            None => format!("echo {}", prompt.trim()),
        };
        Ok(reply(
            vec![tool_use("b1", "bash", json!({ "command": command }))],
            StopReason::ToolUse,
        ))
    }
}

/// Every message's text, for checking what reached a client.
pub(super) fn text_of(said: &[Said]) -> String {
    said.iter()
        .map(|s| match s {
            Said::Message(m) => m.to_string(),
            Said::Blob(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Said::Closed(code) => format!("closed {code}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn positions(items: &[Value]) -> Vec<u64> {
    items.iter().map(|i| i["n"].as_u64().unwrap()).collect()
}

/// Read `client`'s live items until the one matching `last`.
async fn read_until(client: &mut Client, last: impl Fn(&Value) -> bool) -> Vec<Value> {
    let mut items = Vec::new();
    loop {
        let item = client
            .wait_for("a stream item", |m| {
                m["t"] == "event" || m["t"] == "project"
            })
            .await;
        let done = last(&item);
        items.push(item);
        if done {
            return items;
        }
    }
}

fn is_idle(item: &Value, thread: &str) -> bool {
    item["envelope"]["agentId"] == thread
        && item["envelope"]["event"]["type"] == "status"
        && item["envelope"]["event"]["status"] == "idle"
}

// ---- Tests ---------------------------------------------------------------------

#[tokio::test]
async fn two_members_see_the_same_stream_in_the_same_order() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let mut sam = setup.join(&setup.shop, Role::Viewer, "Sam", ip(2)).await;
    let (_, ana_live) = ana.subscribe(0).await;
    let (_, sam_live) = sam.subscribe(0).await;
    assert_eq!(ana_live, sam_live);

    let thread = ana
        .call(json!({
            "method": "createThread", "projectId": setup.shop.id, "prompt": "hello there",
            "options": { "model": "test", "effort": "low", "mode": "autoEdit" },
        }))
        .await
        .unwrap();
    let thread = thread.as_str().unwrap().to_owned();
    let seen_by_ana = read_until(&mut ana, |i| is_idle(i, &thread)).await;
    let seen_by_sam = read_until(&mut sam, |i| is_idle(i, &thread)).await;
    assert_eq!(positions(&seen_by_ana), positions(&seen_by_sam));
    assert_eq!(seen_by_ana, seen_by_sam);
    // Ana started it, and the host says so.
    assert!(
        seen_by_ana
            .iter()
            .any(|i| i["envelope"]["by"] == ana.member()),
        "{seen_by_ana:#?}"
    );
}

#[tokio::test]
async fn a_new_member_waits_is_admitted_after_the_codes_match_and_sees_the_history() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let thread = setup
        .start(
            &setup.shop,
            "before anyone joined",
            PermissionMode::AutoEdit,
        )
        .await;
    setup.wait_idle(&thread).await;

    let link = setup.invite(&setup.shop, Role::Viewer, "Mom").await;
    let key = Arc::new(KeyPair::generate().unwrap());
    let mut mom = Client::connect(&setup.chamber, key.clone(), ip(3)).await;
    let waiting = mom
        .request(json!({ "t": "redeem", "invite": link, "name": "Gisela" }))
        .await
        .unwrap();
    // While waiting, nothing but waiting.
    assert_eq!(
        mom.request(json!({ "t": "subscribe", "after": 0 }))
            .await
            .unwrap_err()["code"],
        "not_admitted"
    );
    // The owner sees the same code in their waiting room.
    let entry = setup
        .chamber
        .members()
        .waiting(Some(&setup.shop.id))
        .into_iter()
        .find(|w| w.device == mom.device())
        .unwrap();
    assert_eq!(json!(entry.code), waiting["code"]);
    setup
        .chamber
        .call_as_owner(Command::Admit {
            device: mom.device(),
        })
        .await
        .unwrap();
    let admitted = mom.wait_for("admitted", |m| m["t"] == "admitted").await;
    assert_eq!(admitted["member"]["label"], "Mom");
    assert_eq!(admitted["member"]["projects"][0]["role"], "viewer");

    let (history, _) = mom.subscribe(0).await;
    let text = Value::Array(history.clone()).to_string();
    assert!(text.contains("before anyone joined"), "{text}");
    assert!(
        history
            .iter()
            .any(|i| i["t"] == "project" && i["event"]["type"] == "memberJoined")
    );

    // Reconnecting, the device is a member straight away.
    drop(mom);
    let again = Client::connect(&setup.chamber, key, ip(3)).await;
    assert_eq!(again.welcome["you"]["status"], "member");
}

#[tokio::test]
async fn admins_hear_when_someone_waits_and_when_they_no_longer_do() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup.join(&setup.shop, Role::Admin, "Ana", ip(1)).await;
    ana.subscribe(0).await;
    let engine_news =
        |kind: &'static str| move |m: &Value| m["t"] == "engine" && m["event"]["type"] == kind;

    for (label, admit, from) in [("Mom", true, ip(3)), ("Dad", false, ip(4))] {
        let link = setup.invite(&setup.shop, Role::Viewer, label).await;
        let key = Arc::new(KeyPair::generate().unwrap());
        let mut joiner = Client::connect(&setup.chamber, key, from).await;
        joiner
            .request(json!({ "t": "redeem", "invite": link, "name": label }))
            .await
            .unwrap();
        let waiting = ana.wait_for("waiting", engine_news("waiting")).await;
        assert_eq!(waiting["event"]["device"], joiner.device());
        assert_eq!(waiting["event"]["projectId"], setup.shop.id);
        assert!(waiting["event"].get("yours").is_none());

        let device = joiner.device();
        let decision = if admit {
            Command::Admit { device }
        } else {
            Command::Deny { device }
        };
        setup.chamber.call_as_owner(decision).await.unwrap();
        // Every admin's devices drop the request, whoever decided.
        let ended = ana
            .wait_for("waitingEnded", engine_news("waitingEnded"))
            .await;
        assert_eq!(ended["event"]["device"], joiner.device());
        assert_eq!(ended["event"]["projectId"], setup.shop.id);
    }
}

#[tokio::test]
async fn a_dropped_connection_resumes_without_gaps_or_repeats() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let key = ana.key.clone();
    let (first, cursor) = ana.subscribe(0).await;
    drop(ana);

    let thread = setup
        .start(&setup.shop, "while you were away", PermissionMode::AutoEdit)
        .await;
    setup.wait_idle(&thread).await;

    let mut ana = Client::connect(&setup.chamber, key, ip(1)).await;
    let (rest, _) = ana.subscribe(cursor).await;
    assert!(rest.iter().all(|i| i["n"].as_u64().unwrap() > cursor));
    let mut all = positions(&first);
    all.extend(positions(&rest));
    let mut sorted = all.clone();
    sorted.dedup();
    assert_eq!(all, sorted, "no repeats");
    assert!(rest.iter().any(|i| is_idle(i, &thread)));

    // From scratch, the same positions in the same order.
    let (whole, _) = ana.subscribe(0).await;
    assert_eq!(positions(&whole), all);

    // A cursor beyond the host's stream starts over.
    let (reset, _) = ana.subscribe(1_000_000).await;
    assert_eq!(reset[0]["t"], "reset");
}

#[tokio::test]
async fn a_member_never_receives_anything_of_a_project_they_are_not_in() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup.join(&setup.shop, Role::Approver, "Ana", ip(1)).await;
    ana.subscribe(0).await;
    let blog = setup
        .start(&setup.blog, "blog-secret-words", PermissionMode::AutoEdit)
        .await;
    setup.wait_idle(&blog).await;
    let shop = setup
        .start(&setup.shop, "shop-words", PermissionMode::AutoEdit)
        .await;
    setup.wait_idle(&shop).await;
    read_until(&mut ana, |i| is_idle(i, &shop)).await;

    let mut said = ana.drain();
    let (history, _) = ana.subscribe(0).await;
    said.extend(history.into_iter().map(Said::Message));
    let text = text_of(&said);
    assert!(!text.contains("blog-secret-words"), "{text}");
    assert!(!text.contains(&blog), "{text}");
    assert!(!text.contains(&setup.blog.id), "{text}");

    // Asking about it looks the same as asking about nothing.
    assert_eq!(
        ana.refused(json!({ "method": "changes", "agentId": blog }))
            .await,
        "not_found"
    );
    assert_eq!(
        ana.refused(json!({ "method": "changes", "agentId": "t_nothing" }))
            .await,
        "not_found"
    );
    let threads = ana.call(json!({ "method": "listThreads" })).await.unwrap();
    assert!(!threads.to_string().contains(&blog));
    let processes = ana
        .call(json!({ "method": "listProcesses", "threadId": null }))
        .await
        .unwrap();
    assert!(!processes.to_string().contains(&blog), "{processes}");
}

#[tokio::test]
async fn the_first_answer_wins_and_the_other_is_told_who_answered() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup.join(&setup.shop, Role::Approver, "Ana", ip(1)).await;
    let mut sam = setup.join(&setup.shop, Role::Approver, "Sam", ip(2)).await;
    ana.subscribe(0).await;
    let thread = setup
        .start(&setup.shop, "ask: ship it", PermissionMode::AutoEdit)
        .await;
    let asked = ana
        .wait_for("a permission request", |m| {
            m["envelope"]["agentId"] == thread
                && m["envelope"]["event"]["type"] == "permissionRequested"
        })
        .await;
    let request = asked["envelope"]["event"]["request"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let answer =
        json!({ "method": "resolvePermission", "requestId": request, "decision": "allowOnce" });
    ana.call(answer.clone()).await.unwrap();
    let lost = sam.call(answer).await.unwrap_err();
    assert_eq!(lost["code"], "conflict");
    assert_eq!(lost["details"]["answeredBy"], ana.member());
    setup.wait_idle(&thread).await;
}

/// The next message of a real session, skipping blobs.
async fn next_message(session: &mut NoiseSession) -> Value {
    loop {
        let incoming = tokio::time::timeout(PATIENCE, Session::recv(session))
            .await
            .expect("the host answered")
            .unwrap();
        if let Incoming::Message(message) = incoming {
            return message;
        }
    }
}

async fn next_matching(session: &mut NoiseSession, found: impl Fn(&Value) -> bool) -> Value {
    loop {
        let message = next_message(session).await;
        if found(&message) {
            return message;
        }
    }
}

#[tokio::test]
async fn a_member_joins_and_follows_a_thread_over_a_real_localhost_session() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/chamber", listener.local_addr().unwrap());
    tokio::spawn(setup.host.clone().serve(listener));
    let link = setup.invite(&setup.shop, Role::Collaborator, "Ana").await;

    let target = Target {
        url,
        expect: Expect::Pinned(*setup.chamber.key().public()),
        device: Arc::new(KeyPair::generate().unwrap()),
        software: crate::build_info::software(),
    };
    let mut session = connect(&target).await.unwrap();
    let welcome = next_message(&mut session).await;
    assert_eq!(welcome["you"]["status"], "stranger");
    let redeem = json!({ "t": "redeem", "id": 1, "invite": link, "name": "Ana" });
    Session::send(&mut session, &redeem).await.unwrap();
    let waiting = next_matching(&mut session, |m| m["id"] == 1).await;
    assert_eq!(
        waiting["value"]["code"],
        verification_code(&Session::handshake_hash(&session))
    );
    let device = target.device.public().device_id();
    setup
        .chamber
        .call_as_owner(Command::Admit { device })
        .await
        .unwrap();
    next_matching(&mut session, |m| m["t"] == "admitted").await;

    let subscribe = json!({ "t": "subscribe", "id": 2, "after": 0 });
    Session::send(&mut session, &subscribe).await.unwrap();
    next_matching(&mut session, |m| m["t"] == "live").await;
    let create = json!({ "t": "call", "id": 3, "cmd": {
        "method": "createThread", "projectId": setup.shop.id, "prompt": "over the wire",
        "options": { "model": "test", "effort": "low", "mode": "autoEdit" },
    }});
    Session::send(&mut session, &create).await.unwrap();
    let created = next_matching(&mut session, |m| m["id"] == 3).await;
    let thread = created["value"].as_str().unwrap().to_owned();
    next_matching(&mut session, |m| is_idle(m, &thread)).await;

    // Removed, the session closes with 4003.
    let member = setup
        .chamber
        .members()
        .member_of(&target.device.public().device_id())
        .unwrap()
        .id;
    setup
        .chamber
        .call_as_owner(Command::RemoveMember {
            project: setup.shop.id.clone(),
            member,
        })
        .await
        .unwrap();
    let ended = loop {
        match tokio::time::timeout(PATIENCE, Session::recv(&mut session)).await {
            Ok(Ok(_)) => continue,
            Ok(Err(e)) => break e,
            Err(_) => panic!("the session stayed open"),
        }
    };
    let closed = ended.downcast_ref::<SessionClosed>().expect("a close");
    assert_eq!(closed.code, close::REVOKED);
}

#[tokio::test]
async fn a_desktop_serves_what_it_shares_and_stops_listening_when_nothing_is() {
    let home = tempfile::tempdir().unwrap();
    let settings = r#"{ "context.projectContext": false, "multiplayer.enabled": true,
                        "multiplayer.listen": "127.0.0.1:0", "multiplayer.lan": false }"#;
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let hub = crate::runners::Hub::open(
        home.path().to_path_buf(),
        super::bundled_extensions(),
        Arc::new(super::Recorder::default()),
    )
    .unwrap();
    use_model(hub.local(), Arc::new(Echoes));
    let repo = tempfile::tempdir().unwrap();
    init_repo(repo.path()).await;
    let project = hub
        .local()
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    // A thread from before sharing, which joiners see.
    let earlier = hub
        .local()
        .create_thread(crate::engine::NewThread {
            project_id: project.id.clone(),
            prompt: "from-before-sharing".into(),
            options: crate::protocol::AgentOptions {
                model: "test".into(),
                effort: crate::protocol::Effort::Low,
                mode: PermissionMode::AutoEdit,
            },
            attachments: Vec::new(),
            share_with: Vec::new(),
            focus_file: None,
        })
        .await
        .unwrap();

    let desktop = crate::runners::DesktopHost::new(hub.clone());
    assert!(
        desktop.chamber().await.is_none(),
        "nothing listens before sharing"
    );
    let policy = ProjectPolicy {
        turns: TurnMode::Host,
        ..ProjectPolicy::default()
    };
    desktop.share(&project.id, policy).await.unwrap();
    // The last address is the listener itself.
    let url = desktop.addresses().await.pop().unwrap();
    let chamber = desktop.chamber().await.unwrap();
    let invite = desktop
        .call_as_owner(Command::CreateInvite {
            project: project.id.clone(),
            role: Role::Viewer,
            label: "Ana".into(),
            expires_in: None,
            uses: None,
            admit: None,
            member: None,
        })
        .await
        .unwrap();

    let target = Target {
        url,
        expect: Expect::Pinned(*chamber.key().public()),
        device: Arc::new(KeyPair::generate().unwrap()),
        software: crate::build_info::software(),
    };
    let mut session = connect(&target).await.unwrap();
    next_message(&mut session).await;
    let redeem = json!({ "t": "redeem", "id": 1, "invite": invite["link"], "name": "Ana" });
    Session::send(&mut session, &redeem).await.unwrap();
    next_matching(&mut session, |m| m["id"] == 1).await;
    let device = target.device.public().device_id();
    desktop
        .call_as_owner(Command::Admit { device })
        .await
        .unwrap();
    next_matching(&mut session, |m| m["t"] == "admitted").await;
    let subscribe = json!({ "t": "subscribe", "id": 2, "after": 0 });
    Session::send(&mut session, &subscribe).await.unwrap();
    let mut history = Vec::new();
    loop {
        let message = next_message(&mut session).await;
        if message["t"] == "live" {
            break;
        }
        history.push(message);
    }
    let text = Value::Array(history).to_string();
    assert!(text.contains(&earlier), "{text}");
    assert!(text.contains("from-before-sharing"), "{text}");

    desktop.unshare(&project.id).await.unwrap();
    assert!(desktop.chamber().await.is_none());
    let ended = loop {
        match tokio::time::timeout(PATIENCE, Session::recv(&mut session)).await {
            Ok(Ok(_)) => continue,
            Ok(Err(e)) => break e,
            Err(_) => panic!("the session stayed open"),
        }
    };
    // As by a host that stopped sharing: she's kept, and back if it shares again.
    let closed = ended.downcast_ref::<SessionClosed>().expect("a close");
    assert_eq!(closed.code, close::SHUTTING_DOWN);
    hub.shutdown();
}

#[tokio::test]
async fn a_runner_host_follows_invites_admissions_and_revocations_from_the_command_line() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/chamber", listener.local_addr().unwrap());
    tokio::spawn(setup.host.clone().serve(listener));

    // What `muon-runner invite` does, in its own process: the same files,
    // opened separately from the running host.
    let data = setup.home.path().to_path_buf();
    let book = Members::open(data.join("members.json")).unwrap();
    let owner = book.owner().unwrap();
    let key = stored_keys::load_or_create(&Store::open(data).unwrap(), KeyRole::Host).unwrap();
    let terms = Terms {
        project: Some(InviteProject {
            id: setup.shop.id.clone(),
            name: setup.shop.name.clone(),
        }),
        role: Role::Collaborator,
        label: "Mom".into(),
        expires_in: None,
        uses: None,
        member: None,
    };
    let invite = book
        .create_invite(&key, "Runner", vec![url.clone()], &owner.id, terms)
        .unwrap();

    let target = Target {
        url,
        expect: Expect::Pinned(*key.public()),
        device: Arc::new(KeyPair::generate().unwrap()),
        software: crate::build_info::software(),
    };
    let device = target.device.public().device_id();
    let mut session = connect(&target).await.unwrap();
    next_message(&mut session).await;
    let redeem = json!({ "t": "redeem", "id": 1, "invite": invite.link, "name": "Gisela" });
    Session::send(&mut session, &redeem).await.unwrap();
    let waiting = next_matching(&mut session, |m| m["id"] == 1).await;
    assert_eq!(waiting["value"]["status"], "waiting");

    // `muon-runner admit`: the open session is let in.
    book.admit(&device).unwrap();
    let admitted = next_matching(&mut session, |m| m["t"] == "admitted").await;
    assert_eq!(admitted["member"]["label"], "Mom");
    let subscribe = json!({ "t": "subscribe", "id": 2, "after": 0 });
    Session::send(&mut session, &subscribe).await.unwrap();
    next_matching(&mut session, |m| m["t"] == "live").await;

    // `muon-runner revoke-device`: the session closes.
    book.revoke_device(&device).unwrap();
    let ended = loop {
        match tokio::time::timeout(PATIENCE, Session::recv(&mut session)).await {
            Ok(Ok(_)) => continue,
            Ok(Err(e)) => break e,
            Err(_) => panic!("the session stayed open"),
        }
    };
    let closed = ended.downcast_ref::<SessionClosed>().expect("a close");
    assert_eq!(closed.code, close::REVOKED);
}
