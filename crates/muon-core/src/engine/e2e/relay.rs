//! Reaching a desktop host through a real `muon-relay` on localhost
//! (docs/multiplayer/protocol.md §3.7): joining, being let in and
//! following a thread through it, with a tap in front of the relay that
//! proves nothing readable passes; a relay that routes to another host;
//! and a registration that drops and comes back.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use super::chamber::Echoes;
use super::{git, use_model};
use crate::chamber::client::{Chamber, ChamberConnector, Target, connect};
use crate::chamber::invites::{Presented, parse};
use crate::chamber::keys::KeyPair;
use crate::chamber::noise::{Expect, LocalIdentity};
use crate::chamber::relay::{self, client_address};
use crate::chamber::server::Upgrader;
use crate::protocol::{
    AgentOptions, Effort, PermissionMode, Project, ProjectPolicy, Role, TurnMode,
};
use crate::runners::shared::Connector;
use crate::runners::transport::{LinkError, Transport};
use crate::runners::wire::Frame;
use crate::runners::{Command, DesktopHost, Hub};

const PATIENCE: Duration = Duration::from_secs(20);
/// What a member types; it must never show up in what the relay passes on.
const CANARY: &str = "relayed-canary-7f3q";

/// A TCP tap in front of the relay: everything the relay sends to hosts
/// and clients (the unmasked direction, so payloads are as the relay saw
/// them), and the path each connection asked for. `cut` drops every open
/// connection, as a network change would.
#[derive(Clone, Default)]
struct Tap {
    seen: Arc<Mutex<Vec<u8>>>,
    paths: Arc<Mutex<Vec<String>>>,
    cut: Arc<Mutex<CancellationToken>>,
}

impl Tap {
    fn seen(&self) -> Vec<u8> {
        self.seen.lock().unwrap().clone()
    }

    fn registrations(&self) -> usize {
        self.paths
            .lock()
            .unwrap()
            .iter()
            .filter(|p| *p == "/h")
            .count()
    }

    fn cut(&self) {
        let mut cut = self.cut.lock().unwrap();
        cut.cancel();
        *cut = CancellationToken::new();
    }

    async fn forward(self, listener: TcpListener, relay: std::net::SocketAddr) {
        loop {
            let Ok((mut outside, _)) = listener.accept().await else {
                return;
            };
            let tap = self.clone();
            let cut = self.cut.lock().unwrap().clone();
            tokio::spawn(async move {
                let mut inside = TcpStream::connect(relay).await.unwrap();
                // The upgrade request is plain HTTP: note its path.
                let mut first = vec![0u8; 4096];
                let n = outside.read(&mut first).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&first[..n]);
                if let Some(path) = request.split_whitespace().nth(1) {
                    tap.paths.lock().unwrap().push(path.to_owned());
                }
                inside.write_all(&first[..n]).await.unwrap();
                let (mut out_read, mut out_write) = outside.split();
                let (mut in_read, mut in_write) = inside.split();
                let upstream = tokio::io::copy(&mut out_read, &mut in_write);
                let downstream = async {
                    let mut buffer = vec![0u8; 65_536];
                    loop {
                        let n = match in_read.read(&mut buffer).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => n,
                        };
                        tap.seen.lock().unwrap().extend_from_slice(&buffer[..n]);
                        if out_write.write_all(&buffer[..n]).await.is_err() {
                            return;
                        }
                    }
                };
                tokio::select! {
                    () = cut.cancelled() => {}
                    _ = upstream => {}
                    () = downstream => {}
                }
            });
        }
    }
}

/// A relay on localhost behind a tap, as a relay behind a reverse proxy:
/// the address hosts and clients use, and the tap.
async fn relay_behind_tap() -> (String, Tap) {
    let outside = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("ws://{}", outside.local_addr().unwrap());
    let inside = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let relay_at = inside.local_addr().unwrap();
    let config = muon_relay::Config::new(&address).unwrap();
    tokio::spawn(muon_relay::Relay::new(config).serve(inside, None));
    let tap = Tap::default();
    tokio::spawn(tap.clone().forward(outside, relay_at));
    (address, tap)
}

/// A desktop sharing one project in `host` mode, with `relay` in
/// `multiplayer.relays`.
struct Sharing {
    _home: tempfile::TempDir,
    _repo: tempfile::TempDir,
    hub: Hub,
    desktop: DesktopHost,
    project: Project,
}

impl Sharing {
    async fn new(relay: &str) -> Self {
        let home = tempfile::tempdir().unwrap();
        let settings = serde_json::json!({
            "context.projectContext": false,
            "multiplayer.enabled": true,
            "multiplayer.listen": "127.0.0.1:0",
            "multiplayer.lan": false,
            "multiplayer.relays": [relay],
        });
        std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
        let hub = Hub::open(
            home.path().to_path_buf(),
            super::bundled_extensions(),
            Arc::new(super::Recorder::default()),
        )
        .unwrap();
        use_model(hub.local(), Arc::new(Echoes));
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q", "-b", "main"]).await;
        git(repo.path(), &["config", "user.email", "t@example.com"]).await;
        git(repo.path(), &["config", "user.name", "t"]).await;
        std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
        git(repo.path(), &["add", "-A"]).await;
        git(repo.path(), &["commit", "-qm", "init"]).await;
        let project = hub
            .local()
            .add_project(repo.path().to_str().unwrap())
            .await
            .unwrap();
        let desktop = DesktopHost::new(hub.clone());
        let policy = ProjectPolicy {
            turns: TurnMode::Host,
            ..ProjectPolicy::default()
        };
        desktop.share(&project.id, policy).await.unwrap();
        Self {
            _home: home,
            _repo: repo,
            hub,
            desktop,
            project,
        }
    }

    async fn host_key(&self) -> crate::chamber::PublicKey {
        *self.desktop.chamber().await.unwrap().key().public()
    }

    async fn invite(&self) -> String {
        let made = self
            .desktop
            .call_as_owner(Command::CreateInvite {
                project: self.project.id.clone(),
                role: Role::Collaborator,
                label: "Ana".into(),
                expires_in: None,
                uses: None,
                admit: None,
                member: None,
            })
            .await
            .unwrap();
        made["link"].as_str().unwrap().to_owned()
    }
}

/// Wait until a client can reach the host with `key` at `url`.
async fn reachable(url: &str, key: crate::chamber::PublicKey) {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    let target = Target {
        url: url.to_owned(),
        expect: Expect::Pinned(key),
        device: Arc::new(KeyPair::generate().unwrap()),
        software: crate::build_info::software(),
    };
    while connect(&target).await.is_err() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "{url} never reached the host"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The frames of `frames` until one whose JSON matches `done`; all as text.
async fn read_until(
    frames: &mut crate::runners::transport::Subscription,
    done: impl Fn(&str) -> bool,
) -> String {
    let mut text = String::new();
    loop {
        let frame: Frame = tokio::time::timeout(PATIENCE, frames.next())
            .await
            .expect("a frame in time")
            .expect("the stream goes on")
            .unwrap();
        let json = serde_json::to_string(&frame).unwrap();
        text.push_str(&json);
        if done(&json) {
            return text;
        }
    }
}

#[tokio::test]
async fn a_member_joins_and_follows_a_thread_through_a_relay_that_sees_no_plaintext() {
    let (relay, tap) = relay_behind_tap().await;
    let sharing = Sharing::new(&relay).await;
    let key = sharing.host_key().await;
    let through_relay = client_address(&relay, &key.host_id());
    reachable(&through_relay, key).await;

    // The invite names the relay beside the direct addresses.
    let link = sharing.invite().await;
    let Presented::Link(parsed) = parse(&link).unwrap() else {
        panic!("a link");
    };
    assert!(
        parsed.body.host.addrs.contains(&through_relay),
        "{:?}",
        parsed.body.host.addrs
    );

    let device = Arc::new(KeyPair::generate().unwrap());
    let connector = ChamberConnector::new(device.clone(), crate::build_info::software());
    let name = format!("Ana {CANARY}");
    let waiting = connector
        .join(&link, Some(&through_relay), None, &name)
        .await
        .unwrap();
    assert_eq!(waiting.host.url, through_relay);
    assert_eq!(waiting.host.key, key);
    let admit = Command::Admit {
        device: device.public().device_id(),
    };
    sharing.desktop.call_as_owner(admit).await.unwrap();
    let admission = waiting.admission.await.unwrap();
    assert_eq!(admission.you.role, Role::Collaborator);

    // Following the project and starting a turn, all through the relay.
    let chamber = Chamber::new(Target {
        url: through_relay.clone(),
        expect: Expect::Pinned(key),
        device: device.clone(),
        software: crate::build_info::software(),
    });
    chamber.hello().await.unwrap();
    let mut frames = chamber.subscribe(0).await.unwrap();
    let create = Command::CreateThread {
        project_id: sharing.project.id.clone(),
        prompt: CANARY.into(),
        options: AgentOptions {
            model: "test".into(),
            effort: Effort::Low,
            mode: PermissionMode::AutoEdit,
        },
        attachments: Vec::new(),
        share_with: Vec::new(),
        focus_file: None,
        base: None,
    };
    let thread = chamber.call(create).await.unwrap();
    let thread = thread.as_str().unwrap().to_owned();
    let followed = read_until(&mut frames, |json| {
        json.contains(&thread) && json.contains("\"status\":\"idle\"")
    })
    .await;
    assert!(followed.contains(CANARY), "the member saw the turn");

    // The relay passed plenty, and none of it readable.
    let seen = tap.seen();
    assert!(
        seen.len() > 4096,
        "only {} bytes went through the relay",
        seen.len()
    );
    let readable = String::from_utf8_lossy(&seen);
    // The tap reads what the relay sends in the clear: its own messages show.
    assert!(
        readable.contains("\"incoming\""),
        "the tap sees the relay's own messages"
    );
    assert!(!readable.contains(CANARY), "the relay saw plaintext");

    // The registration drops (a network change); the host registers again,
    // and the member gets back in through the relay.
    let before = tap.registrations();
    tap.cut();
    reachable(&through_relay, key).await;
    assert!(tap.registrations() > before, "the host registered again");
    let again = chamber.hello().await.unwrap();
    assert_eq!(again.identity.id, admission.you.id);
    sharing.hub.shutdown();
}

#[tokio::test]
async fn a_relay_that_routes_to_another_host_is_caught_by_the_key_check() {
    let (relay, _tap) = relay_behind_tap().await;
    let sharing = Sharing::new(&relay).await;
    let key = sharing.host_key().await;
    reachable(&client_address(&relay, &key.host_id()), key).await;

    // Another host, registered at the same relay under its own key, which
    // the relay hands the member to instead.
    let impostor = Arc::new(KeyPair::generate().unwrap());
    let upgrader = Arc::new(Upgrader::new(LocalIdentity::host(
        impostor.clone(),
        "Tobi's Mac",
        "test",
    )));
    let served = Arc::new(Mutex::new(0usize));
    let counted = served.clone();
    let serve = move |_session| {
        *counted.lock().unwrap() += 1;
        async {}
    };
    let stop = CancellationToken::new();
    relay::host::keep(std::slice::from_ref(&relay), upgrader, serve, stop.clone());
    let swapped = client_address(&relay, &impostor.public().host_id());
    reachable(&swapped, *impostor.public()).await;

    let link = sharing.invite().await;
    let connector = ChamberConnector::new(
        Arc::new(KeyPair::generate().unwrap()),
        crate::build_info::software(),
    );
    let Err(refused) = connector.join(&link, Some(&swapped), None, "Ana").await else {
        panic!("joining another host should fail");
    };
    assert!(
        matches!(refused.downcast_ref(), Some(LinkError::HostKeyChanged)),
        "{refused:#}"
    );
    // `reachable` itself finished one handshake; the member never did.
    assert_eq!(
        *served.lock().unwrap(),
        1,
        "the impostor never got the member's session"
    );
    let waiting = sharing
        .desktop
        .chamber()
        .await
        .unwrap()
        .members()
        .waiting(None);
    assert!(waiting.is_empty(), "nothing was redeemed");
    stop.cancel();
    sharing.hub.shutdown();
}
