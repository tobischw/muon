//! Setting up multiplayer (docs/multiplayer/ux.md §3–4): sharing and
//! joining turn shared projects on, the first share checks who can reach
//! this Mac, trying its relays for real, and someone on the same network
//! reaches it directly.

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;
use serde_json::{Value, json};

use super::{bundled_extensions, git};
use crate::chamber::client::{Target, connect};
use crate::chamber::keys::KeyPair;
use crate::chamber::noise::Expect;
use crate::chamber::relay::client_address;
use crate::chamber::session::NoiseSession;
use crate::chamber::{Incoming, Session};
use crate::preferences::keys;
use crate::protocol::{Project, ProjectPolicy, Role};
use crate::runners::{Command, DesktopHost, Hub};

/// A desktop with one project, on settings that say nothing about multiplayer.
pub(super) struct Desktop {
    _home: tempfile::TempDir,
    _repo: tempfile::TempDir,
    pub hub: Hub,
    pub desktop: DesktopHost,
    pub project: Project,
}

impl Desktop {
    pub async fn new(settings: serde_json::Value) -> Self {
        Self::in_home(tempfile::tempdir().unwrap(), settings).await
    }

    async fn in_home(home: tempfile::TempDir, settings: serde_json::Value) -> Self {
        std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
        let hub = Hub::open(
            home.path().to_path_buf(),
            bundled_extensions(),
            Arc::new(super::Recorder::default()),
        )
        .unwrap();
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
        Self {
            _home: home,
            _repo: repo,
            hub,
            desktop,
            project,
        }
    }
}

/// Settings for a desktop that shares on this Mac only.
pub(super) fn quiet() -> serde_json::Value {
    serde_json::json!({
        "context.projectContext": false,
        "multiplayer.listen": "127.0.0.1:0",
        "multiplayer.lan": false,
    })
}

#[tokio::test]
async fn sharing_turns_shared_projects_on() {
    let mac = Desktop::new(quiet()).await;
    let engine = mac.hub.local();
    assert!(!engine.preference_on(keys::MULTIPLAYER_ENABLED));
    mac.desktop
        .share(&mac.project.id, ProjectPolicy::default())
        .await
        .unwrap();
    assert!(engine.preference_on(keys::MULTIPLAYER_ENABLED));
    // Turned off again in Settings, the next share turns it back on.
    engine
        .set_preference(keys::MULTIPLAYER_ENABLED, Some(false.into()))
        .unwrap();
    mac.desktop.unshare(&mac.project.id).await.unwrap();
    mac.desktop
        .share(&mac.project.id, ProjectPolicy::default())
        .await
        .unwrap();
    assert!(engine.preference_on(keys::MULTIPLAYER_ENABLED));
    mac.desktop.shutdown().await;
}

#[tokio::test]
async fn joining_turns_shared_projects_on_before_it_reaches_the_host() {
    let mac = Desktop::new(quiet()).await;
    // No host answers at this address: joining fails, but the person said yes.
    let refused = mac
        .hub
        .join_project(
            "7KQ4-XM2P-9DRT-Q3VB",
            Some("ws://127.0.0.1:9/chamber"),
            "Ana",
        )
        .await;
    assert!(refused.is_err());
    assert!(mac.hub.local().preference_on(keys::MULTIPLAYER_ENABLED));
}

#[tokio::test]
async fn an_organization_can_keep_shared_projects_off() {
    let home = tempfile::tempdir().unwrap();
    let managed = serde_json::json!({
        "settings": { "multiplayer.enabled": false },
        "lock": ["multiplayer.enabled"],
    });
    std::fs::write(home.path().join("managed.json"), managed.to_string()).unwrap();
    let mac = Desktop::in_home(home, quiet()).await;
    let refused = mac
        .desktop
        .share(&mac.project.id, ProjectPolicy::default())
        .await
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Your organization turned shared projects off on this Mac."
    );
    let refused = mac
        .hub
        .join_project(
            "7KQ4-XM2P-9DRT-Q3VB",
            Some("ws://127.0.0.1:9/chamber"),
            "Ana",
        )
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("organization"), "{refused}");
    assert!(!mac.hub.local().preference_on(keys::MULTIPLAYER_ENABLED));
    assert!(mac.desktop.chamber().await.is_none(), "nothing listens");
}

/// A `muon-relay` on localhost; its address.
async fn relay() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("ws://{}", listener.local_addr().unwrap());
    let config = muon_relay::Config::new(&address).unwrap();
    tokio::spawn(muon_relay::Relay::new(config).serve(listener, None));
    address
}

/// An address nothing listens on.
async fn nothing_there() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("ws://{}", listener.local_addr().unwrap());
    drop(listener);
    address
}

#[tokio::test]
async fn the_setup_check_tries_each_relay_and_leaves_the_hosts_own_registration_up() {
    let (working, dead) = (relay().await, nothing_there().await);
    let mut settings = quiet();
    settings["multiplayer.relays"] = serde_json::json!([working, dead]);
    let mac = Desktop::new(settings).await;

    let before = mac.desktop.check_reachability().await;
    let tried: Vec<(&str, bool)> = before
        .relays
        .iter()
        .map(|r| (r.url.as_str(), r.reachable))
        .collect();
    assert_eq!(tried, [(working.as_str(), true), (dead.as_str(), false)]);
    assert!(!before.local_network, "127.0.0.1 is this Mac only");

    // Sharing registers the host at the relay; checking again doesn't
    // replace that registration, since the check uses a throwaway key.
    mac.desktop
        .share(&mac.project.id, ProjectPolicy::default())
        .await
        .unwrap();
    let chamber = mac.desktop.chamber().await.unwrap();
    let host = *chamber.key().public();
    let target = Target {
        url: client_address(&working, &host.host_id()),
        expect: Expect::Pinned(host),
        device: Arc::new(KeyPair::generate().unwrap()),
        software: crate::build_info::software(),
    };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while connect(&target).await.is_err() {
        assert!(tokio::time::Instant::now() < deadline, "never registered");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let after = mac.desktop.check_reachability().await;
    assert!(after.relays[0].reachable);
    connect(&target)
        .await
        .expect("the host's own registration is still up");
    mac.desktop.shutdown().await;
}

/// A member's session with `mac` at `url`: a new device redeems an invite
/// to its project and is let in.
pub(super) async fn let_in(mac: &Desktop, url: &str) -> NoiseSession {
    let chamber = mac.desktop.chamber().await.unwrap();
    let invite = mac
        .desktop
        .call_as_owner(Command::CreateInvite {
            project: mac.project.id.clone(),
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
        url: url.to_owned(),
        expect: Expect::Pinned(*chamber.key().public()),
        device: Arc::new(KeyPair::generate().unwrap()),
        software: crate::build_info::software(),
    };
    let mut session = connect(&target).await.unwrap();
    let redeem = json!({ "t": "redeem", "id": 1, "invite": invite["link"], "name": "Ana" });
    Session::send(&mut session, &redeem).await.unwrap();
    next_matching(&mut session, |m| m["id"] == 1).await;
    let device = target.device.public().device_id();
    mac.desktop
        .call_as_owner(Command::Admit { device })
        .await
        .unwrap();
    next_matching(&mut session, |m| m["t"] == "admitted").await;
    session
}

async fn next_matching(session: &mut NoiseSession, found: impl Fn(&Value) -> bool) -> Value {
    loop {
        let incoming = tokio::time::timeout(Duration::from_secs(20), Session::recv(session))
            .await
            .expect("the host answered")
            .unwrap();
        if let Incoming::Message(message) = incoming
            && found(&message)
        {
            return message;
        }
    }
}

/// The first address on a local network (RFC 1918) among `addresses`.
fn on_the_local_network(addresses: &[String]) -> Option<Url> {
    addresses
        .iter()
        .filter_map(|a| Url::parse(a).ok())
        .find(|url| {
            url.host_str()
                .and_then(|host| host.parse::<Ipv4Addr>().ok())
                .is_some_and(|ip| ip.is_private())
        })
}

#[tokio::test]
async fn someone_on_the_same_network_joins_over_plain_ws() {
    let mut settings = quiet();
    settings["multiplayer.lan"] = true.into();
    let mac = Desktop::new(settings).await;
    let Some(planned) = on_the_local_network(&mac.desktop.addresses().await) else {
        eprintln!("skipped: this computer has no local network address to listen on");
        return;
    };
    assert!(mac.desktop.check_reachability().await.local_network);

    mac.desktop
        .share(&mac.project.id, ProjectPolicy::default())
        .await
        .unwrap();
    // Invites offer it after Tailscale and relays, and before this Mac itself.
    let addresses = mac.desktop.addresses().await;
    let url = on_the_local_network(&addresses).expect("invites offer the local network");
    assert_eq!(url.host_str(), planned.host_str());
    let at = addresses.iter().position(|a| *a == url.as_str()).unwrap();
    assert_eq!(at, addresses.len() - 2, "{addresses:?}");
    assert!(
        addresses[at + 1].starts_with("ws://127.0.0.1:"),
        "{addresses:?}"
    );

    // Plain ws:// to a private address that isn't this machine's loopback,
    // with the host's key checked inside the session.
    let _member = let_in(&mac, url.as_str()).await;
    mac.desktop.shutdown().await;
}

#[tokio::test]
async fn with_same_network_off_this_mac_listens_only_where_it_did() {
    let mac = Desktop::new(quiet()).await;
    assert!(!mac.desktop.check_reachability().await.local_network);
    mac.desktop
        .share(&mac.project.id, ProjectPolicy::default())
        .await
        .unwrap();
    let addresses = mac.desktop.addresses().await;
    assert!(on_the_local_network(&addresses).is_none(), "{addresses:?}");
    mac.desktop.shutdown().await;
}
