//! Devices that aren't let in yet (docs/multiplayer/protocol.md §2.4,
//! §10.5): a stranger has a minute to redeem an invite, a waiting device
//! until its wait runs out, and one address may hold only a few such
//! sessions open. Members are held to neither.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::chamber::{Client, Echoes, Said, Setup, ip};
use crate::chamber::keys::KeyPair;
use crate::chamber::session::close;
use crate::protocol::Role;

async fn stranger(setup: &Setup, last: u8) -> Client {
    Client::connect(
        &setup.chamber,
        Arc::new(KeyPair::generate().unwrap()),
        ip(last),
    )
    .await
}

/// Run the paused clock forward and let the host's tasks catch up.
async fn advance(by: Duration) {
    tokio::time::advance(by).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

/// The close code the host sent, if it closed the session yet.
fn closed_yet(client: &mut Client) -> Option<u16> {
    client.drain().into_iter().find_map(|said| match said {
        Said::Closed(code) => Some(code),
        _ => None,
    })
}

#[tokio::test]
async fn a_stranger_who_never_redeems_is_closed_after_a_minute() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut idle = stranger(&setup, 1).await;
    tokio::time::pause();
    advance(Duration::from_secs(59)).await;
    assert_eq!(closed_yet(&mut idle), None, "still in time");
    advance(Duration::from_secs(2)).await;
    let notice = idle.wait_for("the notice", |m| m["t"] == "notice").await;
    assert_eq!(notice["code"], "notLetIn");
    assert_eq!(idle.closed().await, close::NOT_LET_IN);
}

#[tokio::test]
async fn a_device_in_the_waiting_room_stays_until_its_wait_runs_out() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let link = setup.invite(&setup.shop, Role::Viewer, "Ana").await;
    let mut ana = stranger(&setup, 1).await;
    let waiting = ana
        .request(json!({ "t": "redeem", "invite": link, "name": "Ana" }))
        .await
        .unwrap();
    assert_eq!(waiting["status"], "waiting");
    tokio::time::pause();
    advance(Duration::from_secs(61)).await;
    assert_eq!(closed_yet(&mut ana), None, "the minute is for redeeming");
    // The waiting room keeps a request for 15 minutes.
    advance(Duration::from_secs(14 * 60)).await;
    assert_eq!(ana.closed().await, close::NOT_LET_IN);
}

#[tokio::test]
async fn one_address_holds_four_strangers_and_members_are_held_to_neither_rule() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup.join(&setup.shop, Role::Viewer, "Ana", ip(9)).await;
    let mut strangers = Vec::new();
    for _ in 0..4 {
        strangers.push(stranger(&setup, 9).await);
    }

    // A fifth from the same address is turned away before its welcome.
    let mut fifth = Client::open(
        &setup.chamber,
        Arc::new(KeyPair::generate().unwrap()),
        ip(9),
    );
    let notice = fifth.wait_for("the notice", |m| m["t"] == "notice").await;
    assert_eq!(notice["code"], "tooManyFromAddress");
    assert_eq!(fifth.closed().await, close::RATE_LIMITED);
    // Another address isn't, and neither is a member from this one.
    stranger(&setup, 10).await;
    let laptop = Client::connect(&setup.chamber, ana.key.clone(), ip(9)).await;
    assert_eq!(laptop.welcome["you"]["status"], "member");

    // The minute runs out for the strangers, not for Ana.
    tokio::time::pause();
    advance(Duration::from_secs(61)).await;
    for stranger in &mut strangers {
        assert_eq!(stranger.closed().await, close::NOT_LET_IN);
    }
    assert_eq!(closed_yet(&mut ana), None);
    ana.subscribe(0).await;
}
