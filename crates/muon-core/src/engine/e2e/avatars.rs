//! People's pictures in shared projects (docs/multiplayer/protocol.md §2.2,
//! §12.6), over localhost Chamber sessions: a desktop that joins sends its
//! picture, the host keeps it by hash, another member's desktop fetches it
//! by hash once, and changing or removing it reaches them. A member can't
//! make the host keep anything but a picture, nor read one they can't see.

use std::sync::Arc;
use std::time::Duration;

use image::ImageFormat;
use serde_json::{Value, json};

use super::bundled_extensions;
use super::chamber::{Client, Echoes, Setup, init_repo, ip};
use crate::avatar;
use crate::chamber::client::{Target, connect};
use crate::chamber::host::ChamberHost;
use crate::chamber::keys::KeyPair;
use crate::chamber::members::verification_code;
use crate::chamber::noise::Expect;
use crate::chamber::session::{NoiseSession, SessionClosed, close};
use crate::chamber::sso::fake_issuer::{FakeIssuer, Person};
use crate::chamber::sso::nonce;
use crate::chamber::{BlobPurpose, Directory, Incoming, Session};
use crate::engine::EventSink;
use crate::image_fit::testing::sample;
use crate::protocol::{EngineEvent, Envelope, Project, ProjectEvent, ProjectPolicy, Role};
use crate::runners::{Command, DesktopHost, Hub};

const PATIENCE: Duration = Duration::from_secs(20);

/// A desktop's window that hears nothing.
struct Quiet;

impl EventSink for Quiet {
    fn emit(&self, _: &Envelope) {}
    fn engine_event(&self, _: &EngineEvent) {}
}

async fn eventually(what: &str, done: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Someone's Muon, with its own `~/.muon`.
struct Desktop {
    home: tempfile::TempDir,
    hub: Hub,
}

impl Desktop {
    fn open() -> Self {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("settings.json"), "{}").unwrap();
        let hub = Hub::open(
            home.path().to_path_buf(),
            bundled_extensions(),
            Arc::new(Quiet),
        )
        .unwrap();
        Self { home, hub }
    }

    /// Join `project` on `setup`'s host at `url` as `name`, let in by its
    /// owner; answers the host's runner id here.
    async fn join(&self, setup: &Setup, project: &Project, url: &str, name: &str) -> String {
        let link = setup.invite(project, Role::Collaborator, name).await;
        let joined = self.hub.join_project(&link, Some(url), name).await.unwrap();
        let device = setup.chamber.members().waiting(Some(&project.id))[0]
            .device
            .clone();
        setup
            .chamber
            .call_as_owner(Command::Admit { device })
            .await
            .unwrap();
        self.hub.await_admission(&joined.runner).await.unwrap().id
    }

    fn member_id(&self, runner: &str) -> String {
        self.hub.runner_status(runner).unwrap().you.unwrap().id
    }
}

/// The picture the host keeps for `member`, by hash.
fn hosts_avatar(setup: &Setup, member: &str) -> Option<String> {
    setup
        .chamber
        .members()
        .record(&member.into())
        .unwrap()
        .avatar
}

fn kept_by_host(setup: &Setup, hash: &str) -> Option<Vec<u8>> {
    std::fs::read(setup.home.path().join(format!("avatars/{hash}.webp"))).ok()
}

/// What `desktop` last heard of `member`'s picture.
fn heard_avatar(desktop: &Desktop, member: &str) -> Option<Option<String>> {
    desktop
        .hub
        .snapshot()
        .project_events
        .iter()
        .rev()
        .find_map(|item| match &item.event {
            ProjectEvent::AvatarChanged { member: m, avatar } if m == member => {
                Some(avatar.clone())
            }
            ProjectEvent::MemberJoined { member: m, .. } if m.id == member => {
                Some(m.avatar.clone())
            }
            _ => None,
        })
}

#[tokio::test]
async fn a_picture_goes_to_the_host_by_hash_and_others_fetch_it_once() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/chamber", listener.local_addr().unwrap());
    tokio::spawn(setup.host.clone().serve(listener));

    // Ana has a picture before she joins: a big photo, kept small.
    let ana = Desktop::open();
    let photo = sample(2400, 1600, ImageFormat::Jpeg);
    let first = ana.hub.set_profile_picture(photo).await.unwrap();
    let first = first.picture.expect("a picture");
    let ana_runner = ana.join(&setup, &setup.shop, &url, "Ana").await;
    let ana_id = ana.member_id(&ana_runner);

    // Joining sends it; the host keeps it under its hash, and only the hash
    // goes in the member book and the roster.
    eventually("the host has Ana's picture", || {
        hosts_avatar(&setup, &ana_id).as_ref() == Some(&first)
    })
    .await;
    let kept = kept_by_host(&setup, &first).expect("kept by hash");
    assert_eq!(avatar::hash_of(&kept), first);
    assert!(kept.len() <= avatar::MAX_BYTES);
    let book = std::fs::read_to_string(setup.home.path().join("members.json")).unwrap();
    assert!(book.contains(&first) && book.len() < 64 * 1024);

    // Sam's Muon fetches it by hash once, and keeps it.
    let sam = Desktop::open();
    let sam_runner = sam.join(&setup, &setup.shop, &url, "Sam").await;
    eventually("Sam hears of Ana's picture", || {
        heard_avatar(&sam, &ana_id) == Some(Some(first.clone()))
    })
    .await;
    let fetched = sam.hub.member_avatar(&sam_runner, &first).await.unwrap();
    assert_eq!(fetched, kept);
    let cached = sam.home.path().join(format!("avatar-cache/{first}.webp"));
    assert_eq!(std::fs::read(&cached).unwrap(), kept);
    // Fetched once: kept here, it shows even when the host can't send it.
    std::fs::remove_file(setup.home.path().join(format!("avatars/{first}.webp"))).unwrap();
    assert_eq!(
        sam.hub.member_avatar(&sam_runner, &first).await.unwrap(),
        kept
    );
    // A hash nobody there goes by isn't asked for.
    let stranger = avatar::hash_of(b"someone else");
    assert!(sam.hub.member_avatar(&sam_runner, &stranger).await.is_err());
    assert!(
        sam.hub
            .member_avatar(&sam_runner, "../config.json")
            .await
            .is_err()
    );

    // Changing it sends the new one, and Sam hears its hash.
    let second = ana
        .hub
        .set_profile_picture(sample(300, 500, ImageFormat::Png))
        .await
        .unwrap()
        .picture
        .unwrap();
    assert_ne!(second, first);
    eventually("the host has the new picture", || {
        hosts_avatar(&setup, &ana_id).as_ref() == Some(&second)
    })
    .await;
    assert!(kept_by_host(&setup, &second).is_some());
    eventually("Sam hears of the new picture", || {
        heard_avatar(&sam, &ana_id) == Some(Some(second.clone()))
    })
    .await;
    assert!(sam.hub.member_avatar(&sam_runner, &second).await.is_ok());

    // Removing it clears the hash everywhere, and the file goes.
    ana.hub.remove_profile_picture().await.unwrap();
    eventually("the host has no picture for Ana", || {
        hosts_avatar(&setup, &ana_id).is_none()
    })
    .await;
    assert!(kept_by_host(&setup, &second).is_none());
    eventually("Sam hears it's gone", || {
        heard_avatar(&sam, &ana_id) == Some(None)
    })
    .await;
    ana.hub.shutdown();
    sam.hub.shutdown();
}

async fn next_matching(session: &mut NoiseSession, found: impl Fn(&Value) -> bool) -> Value {
    loop {
        let incoming = tokio::time::timeout(PATIENCE, Session::recv(session))
            .await
            .expect("an answer in time")
            .unwrap();
        if let Incoming::Message(message) = incoming
            && found(&message)
        {
            return message;
        }
    }
}

async fn request(session: &mut NoiseSession, id: u64, mut message: Value) -> Value {
    message["id"] = json!(id);
    Session::send(session, &message).await.unwrap();
    next_matching(session, |m| m["id"] == id).await
}

fn code(answer: &Value) -> &str {
    assert_eq!(answer["t"], "error", "{answer}");
    answer["code"].as_str().unwrap()
}

#[tokio::test]
async fn a_member_cant_make_the_host_keep_anything_but_a_picture() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/chamber", listener.local_addr().unwrap());
    tokio::spawn(setup.host.clone().serve(listener));
    let link = setup
        .invite(&setup.blog, Role::Collaborator, "Mallory")
        .await;
    let target = Target {
        url,
        expect: Expect::Pinned(*setup.chamber.key().public()),
        device: Arc::new(KeyPair::generate().unwrap()),
        software: crate::build_info::software(),
    };
    let mut session = connect(&target).await.unwrap();
    next_matching(&mut session, |m| m["t"] == "welcome").await;
    // Before being let in, nothing about pictures is answered.
    let early = request(&mut session, 1, json!({ "t": "setAvatar" })).await;
    assert_eq!(code(&early), "not_admitted");
    let redeem = json!({ "t": "redeem", "invite": link, "name": "Mallory" });
    let waiting = request(&mut session, 2, redeem).await;
    assert_eq!(
        waiting["value"]["code"],
        verification_code(&Session::handshake_hash(&session))
    );
    let device = target.device.public().device_id();
    setup
        .chamber
        .call_as_owner(Command::Admit {
            device: device.clone(),
        })
        .await
        .unwrap();
    next_matching(&mut session, |m| m["t"] == "admitted").await;
    let member = setup.chamber.members().member_of(&device).unwrap().id;

    // Something that isn't a picture, under the picture's name.
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>";
    Session::send_blob(&mut session, 1, BlobPurpose::Avatar, svg)
        .await
        .unwrap();
    let refused = request(&mut session, 3, json!({ "t": "setAvatar", "blob": 1 })).await;
    assert_eq!(code(&refused), "invalid");
    // A real image, but too many pixels.
    let mut big = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(1000, 1000, image::Rgb([20, 40, 60]))
        .write_to(&mut big, ImageFormat::Png)
        .unwrap();
    let big = big.into_inner();
    Session::send_blob(&mut session, 2, BlobPurpose::Avatar, &big)
        .await
        .unwrap();
    let refused = request(&mut session, 4, json!({ "t": "setAvatar", "blob": 2 })).await;
    assert_eq!(code(&refused), "invalid");
    // A blob that was never sent.
    let refused = request(&mut session, 5, json!({ "t": "setAvatar", "blob": 9 })).await;
    assert_eq!(code(&refused), "not_found");
    // Reading: nothing that isn't a hash, nothing that isn't visible.
    let read = |hash: &str| json!({ "t": "readAvatar", "hash": hash });
    assert_eq!(
        code(&request(&mut session, 6, read("../members.json")).await),
        "invalid"
    );
    let elsewhere = avatar::prepare(&sample(64, 64, ImageFormat::Png)).unwrap();
    std::fs::create_dir_all(setup.home.path().join("avatars")).unwrap();
    let hidden = setup
        .home
        .path()
        .join(format!("avatars/{}.webp", elsewhere.hash));
    std::fs::write(&hidden, &elsewhere.bytes).unwrap();
    assert_eq!(
        code(&request(&mut session, 7, read(&elsewhere.hash)).await),
        "not_found"
    );

    // Nothing was kept, and Mallory still has no picture.
    assert_eq!(
        setup.chamber.members().record(&member).unwrap().avatar,
        None
    );
    let kept: Vec<_> = std::fs::read_dir(setup.home.path().join("avatars"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(kept, [hidden]);

    // A good picture is taken, and comes back by hash.
    let good = avatar::prepare(&sample(200, 200, ImageFormat::Png)).unwrap();
    Session::send_blob(&mut session, 3, BlobPurpose::Avatar, &good.bytes)
        .await
        .unwrap();
    let taken = request(&mut session, 8, json!({ "t": "setAvatar", "blob": 3 })).await;
    assert_eq!(taken["value"]["avatar"], json!(good.hash));
    let answer = request(&mut session, 9, read(&good.hash)).await;
    assert_eq!(answer["t"], "result");

    // Over the size limit, the blob is refused before it's read: the
    // session ends as too large.
    let oversize = json!({
        "t": "blobStart", "blob": 4, "size": avatar::MAX_BYTES + 1,
        "sha256": "00", "purpose": "avatar",
    });
    Session::send(&mut session, &oversize).await.unwrap();
    let ended = loop {
        match tokio::time::timeout(PATIENCE, Session::recv(&mut session)).await {
            Ok(Ok(_)) => continue,
            Ok(Err(e)) => break e,
            Err(_) => panic!("the session stayed open"),
        }
    };
    let closed = ended.downcast_ref::<SessionClosed>().expect("a close");
    assert_eq!(closed.code, close::TOO_LARGE);
    assert_eq!(
        setup.chamber.members().record(&member).unwrap().avatar,
        Some(good.hash)
    );
}

/// Someone joins `project` on `chamber` as a collaborator, let in by its owner.
async fn join(chamber: &Arc<ChamberHost>, project: &Project, name: &str) -> Client {
    let invite = Command::CreateInvite {
        project: project.id.clone(),
        role: Role::Collaborator,
        label: name.into(),
        expires_in: None,
        uses: None,
        admit: None,
        member: None,
    };
    let made = chamber.call_as_owner(invite).await.unwrap();
    let key = Arc::new(KeyPair::generate().unwrap());
    let mut client = Client::connect(chamber, key, ip(1)).await;
    let redeem = json!({ "t": "redeem", "invite": made["link"], "name": name });
    client.request(redeem).await.unwrap();
    let device = client.device();
    chamber
        .call_as_owner(Command::Admit { device })
        .await
        .unwrap();
    client.wait_for("admitted", |m| m["t"] == "admitted").await;
    client
}

#[tokio::test]
async fn a_desktop_that_shares_shows_its_persons_picture_and_keeps_its_members() {
    let home = tempfile::tempdir().unwrap();
    let settings = r#"{ "context.projectContext": false, "multiplayer.enabled": true,
                        "multiplayer.listen": "127.0.0.1:0", "multiplayer.lan": false }"#;
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let hub = Hub::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Quiet),
    )
    .unwrap();
    let mine = hub
        .set_profile_picture(sample(500, 500, ImageFormat::Png))
        .await
        .unwrap()
        .picture
        .unwrap();
    let repo = tempfile::tempdir().unwrap();
    init_repo(repo.path()).await;
    let project = hub
        .local()
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let desktop = DesktopHost::new(hub.clone());
    desktop
        .share(&project.id, ProjectPolicy::default())
        .await
        .unwrap();
    let chamber = desktop.chamber().await.unwrap();

    // The owner's picture is the profile's, and members can read it.
    assert_eq!(chamber.owner().avatar.as_ref(), Some(&mine));
    let mut ana = join(&chamber, &project, "Ana").await;
    let (items, _) = ana.subscribe(0).await;
    let owner_joined = items
        .iter()
        .find(|i| i["event"]["type"] == "memberJoined" && i["event"]["member"]["role"] == "owner")
        .unwrap();
    assert_eq!(owner_joined["event"]["member"]["avatar"], json!(mine));
    let read = ana
        .request(json!({ "t": "readAvatar", "hash": mine }))
        .await
        .unwrap();
    assert!(read["blob"].is_u64());

    // A member's picture is kept here, and this Mac's window shows it.
    let theirs = avatar::prepare(&sample(90, 90, ImageFormat::Png)).unwrap();
    ana.send_blob(1, BlobPurpose::Avatar, &theirs.bytes);
    let set = ana
        .request(json!({ "t": "setAvatar", "blob": 1 }))
        .await
        .unwrap();
    assert_eq!(set["avatar"], json!(theirs.hash));
    let shown = hub.member_avatar("local", &theirs.hash).await.unwrap();
    assert_eq!(shown, theirs.bytes);
    assert_eq!(hub.member_avatar("local", &mine).await.unwrap().len(), {
        std::fs::read(home.path().join("profile/picture.webp"))
            .unwrap()
            .len()
    });

    // A new picture in the profile is the owner's at once.
    let next = hub
        .set_profile_picture(sample(64, 64, ImageFormat::Gif))
        .await
        .unwrap()
        .picture
        .unwrap();
    chamber.owner_avatar_from_profile();
    assert_eq!(chamber.owner().avatar.as_ref(), Some(&next));
    let changed = ana
        .wait_for("the owner's new picture", |m| {
            m["t"] == "project"
                && m["event"]["type"] == "avatarChanged"
                && m["event"]["avatar"] == json!(next)
        })
        .await;
    assert_eq!(changed["by"], json!(chamber.owner().id));
    desktop.shutdown().await;
    hub.shutdown();
}

#[tokio::test]
async fn a_company_account_brings_its_picture_once_when_the_host_takes_them() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let issuer = FakeIssuer::start("muon-desktop").await;
    let photo = sample(640, 480, ImageFormat::Jpeg);
    let ana_url = issuer.serve_picture("ana.jpg", "image/jpeg", photo.clone());
    let bo_url = issuer.serve_picture("bo", "text/html", b"<html>not a picture</html>".to_vec());
    issuer.add(Person::new("00u1ana", "Ana Lopes", "ana@acme.com").with_picture(&ana_url));
    issuer.add(Person::new("00u2bo", "Bo", "bo@acme.com").with_picture(&bo_url));
    let settings = json!({
        "context.projectContext": false,
        "multiplayer.sso": { "issuer": issuer.issuer, "clientId": "muon-desktop", "pictures": true },
    });
    std::fs::write(
        setup.home.path().join("settings.json"),
        settings.to_string(),
    )
    .unwrap();

    let sign_in = |client: &mut Client, sub: &str| {
        let (code, verifier, redirect_uri) = issuer.code_for(sub, &nonce(&client.hash));
        json!({ "t": "signIn", "code": code, "verifier": verifier, "redirectUri": redirect_uri })
    };
    let key = Arc::new(KeyPair::generate().unwrap());
    let mut ana = Client::connect(&setup.chamber, key, ip(1)).await;
    let message = sign_in(&mut ana, "00u1ana");
    let signed_in = ana.request(message).await.unwrap();
    let expected = avatar::prepare(&photo).unwrap();
    assert_eq!(signed_in["member"]["avatar"], json!(expected.hash));
    let member = signed_in["member"]["id"].as_str().unwrap().to_owned();
    assert_eq!(kept_by_host(&setup, &expected.hash), Some(expected.bytes));

    // Once: removed, signing in again doesn't bring it back.
    ana.request(json!({ "t": "setAvatar" })).await.unwrap();
    assert_eq!(hosts_avatar(&setup, &member), None);
    let key = Arc::new(KeyPair::generate().unwrap());
    let mut ana2 = Client::connect(&setup.chamber, key, ip(2)).await;
    let message = sign_in(&mut ana2, "00u1ana");
    let second = ana2.request(message).await.unwrap();
    assert_eq!(second["member"]["id"], json!(member));
    assert!(second["member"].get("avatar").is_none_or(Value::is_null));

    // What isn't an image is refused, and nothing is kept.
    let key = Arc::new(KeyPair::generate().unwrap());
    let mut bo = Client::connect(&setup.chamber, key, ip(3)).await;
    let message = sign_in(&mut bo, "00u2bo");
    let signed_in = bo.request(message).await.unwrap();
    assert!(signed_in["member"].get("avatar").is_none_or(Value::is_null));
}
