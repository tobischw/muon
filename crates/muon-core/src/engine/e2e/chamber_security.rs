//! What a shared host refuses (docs/multiplayer/protocol.md §10.8, the
//! parts WP2 covers): forged and replayed invites, every command above a
//! member's role, probing other projects, a removed member's session, and
//! the host's secrets reaching members.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};

use super::chamber::{Client, Echoes, Setup, ip, text_of};
use crate::chamber::keys::KeyPair;
use crate::protocol::{PermissionMode, Role};
use crate::runners::Command;

/// A link with its body's role changed to `admin`, signature kept.
fn promoted(link: &str) -> String {
    let rest = link.strip_prefix("muon://join#c1.").unwrap();
    let mut parts: Vec<String> = rest.split('.').map(str::to_owned).collect();
    let mut body: Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(&parts[0]).unwrap()).unwrap();
    body["role"] = json!("admin");
    parts[0] = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&body).unwrap());
    format!("muon://join#c1.{}", parts.join("."))
}

async fn stranger(setup: &Setup, last: u8) -> Client {
    Client::connect(
        &setup.chamber,
        Arc::new(KeyPair::generate().unwrap()),
        ip(last),
    )
    .await
}

async fn redeem(client: &mut Client, invite: &str) -> Result<Value, Value> {
    client
        .request(json!({ "t": "redeem", "invite": invite, "name": "Someone" }))
        .await
}

fn code(error: Result<Value, Value>) -> String {
    error.expect_err("refused")["code"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn forged_edited_and_replayed_invites_fail_and_redemptions_are_rate_limited() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let link = setup.invite(&setup.shop, Role::Viewer, "Mom").await;

    let mut forger = stranger(&setup, 9).await;
    assert_eq!(
        code(redeem(&mut forger, &promoted(&link)).await),
        "invite_invalid"
    );
    assert_eq!(
        code(redeem(&mut forger, "muon://join#c1.AAAA.BBBB.CCCC").await),
        "invite_invalid"
    );

    // Admitted once, the link is used up for anyone who replays it.
    let mut mom = stranger(&setup, 1).await;
    redeem(&mut mom, &link).await.unwrap();
    setup
        .chamber
        .call_as_owner(Command::Admit {
            device: mom.device(),
        })
        .await
        .unwrap();
    let mut replay = stranger(&setup, 2).await;
    assert_eq!(code(redeem(&mut replay, &link).await), "invite_used_up");

    // Five attempts a minute from one address, then no more.
    let mut guesser = stranger(&setup, 3).await;
    for _ in 0..5 {
        assert_eq!(
            code(redeem(&mut guesser, "muon://join#c1.AAAA.BBBB.CCCC").await),
            "invite_invalid"
        );
    }
    assert_eq!(code(redeem(&mut guesser, &link).await), "rate_limited");
}

/// A shop thread waiting on a permission prompt, with a queued message of
/// Sam's and a process: something real for every command to name.
struct Busy {
    thread: String,
    request: String,
    queued: String,
    process: String,
}

async fn busy(setup: &Setup, sam: &mut Client) -> Busy {
    sam.subscribe(0).await;
    let thread = setup
        .start(&setup.shop, "ask: deploy", PermissionMode::AutoEdit)
        .await;
    let asked = sam
        .wait_for("a permission request", |m| {
            m["envelope"]["agentId"] == thread
                && m["envelope"]["event"]["type"] == "permissionRequested"
        })
        .await;
    let request = asked["envelope"]["event"]["request"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    sam.call(json!({ "method": "sendMessage", "agentId": thread, "text": "and then tests", "mode": "queue" }))
        .await
        .unwrap();
    let queued = sam
        .wait_for("the queued message", |m| {
            m["envelope"]["event"]["type"] == "messageQueued"
        })
        .await;
    let queued = queued["envelope"]["event"]["messageId"]
        .as_str()
        .unwrap()
        .to_owned();
    let other = setup
        .start(&setup.shop, "listing", PermissionMode::AutoEdit)
        .await;
    setup.wait_idle(&other).await;
    let processes = sam
        .call(json!({ "method": "listProcesses", "threadId": other }))
        .await
        .unwrap();
    let process = processes[0]["id"].as_str().unwrap().to_owned();
    Busy {
        thread,
        request,
        queued,
        process,
    }
}

fn send_commands(project: &str, b: &Busy) -> Vec<Value> {
    let options = json!({ "model": "test", "effort": "low", "mode": "ask" });
    let t = &b.thread;
    vec![
        json!({ "method": "createThread", "projectId": project, "prompt": "x", "options": options }),
        json!({ "method": "sendMessage", "agentId": t, "text": "x", "mode": "steer" }),
        json!({ "method": "cancelQueuedMessage", "agentId": t, "messageId": b.queued }),
        json!({ "method": "interruptWith", "agentId": t, "messageId": b.queued }),
        json!({ "method": "retryTurn", "agentId": t }),
        json!({ "method": "resumeTurn", "agentId": t }),
        json!({ "method": "configure", "agentId": t, "options": options }),
        json!({ "method": "cancel", "agentId": t }),
        json!({ "method": "rename", "agentId": t, "title": "x" }),
        json!({ "method": "archive", "agentId": t, "archived": true }),
        json!({ "method": "fork", "agentId": t, "turn": 1 }),
        json!({ "method": "editTasks", "agentId": t, "ops": [] }),
        json!({ "method": "submitWidget", "agentId": t, "widgetId": "w", "values": {} }),
        json!({ "method": "dismissWidget", "agentId": t, "widgetId": "w" }),
        json!({ "method": "answerQuestion", "requestId": b.request, "answers": null }),
        json!({ "method": "scheduleThread", "projectId": project, "request": {} }),
        json!({ "method": "updateSchedule", "threadId": t, "edit": {} }),
        json!({ "method": "cancelSchedule", "threadId": t }),
        json!({ "method": "cancelReminder", "threadId": t, "reminderId": "r" }),
        json!({ "method": "runNow", "threadId": t }),
        json!({ "method": "stopProcess", "processId": b.process }),
        json!({ "method": "claimTurn", "agentId": t, "turn": 1 }),
        json!({ "method": "takeOverTurn", "agentId": t, "turn": 1 }),
        json!({ "method": "turnContext", "lease": "l_1", "after": 0 }),
        json!({ "method": "step", "lease": "l_1", "index": 0, "content": [], "model": "m",
                "usage": crate::protocol::Usage::default() }),
        json!({ "method": "toolCall", "lease": "l_1", "callId": "c", "name": "bash", "input": {} }),
        json!({ "method": "pauseTurn", "lease": "l_1", "reason": "budget" }),
        json!({ "method": "endTurn", "lease": "l_1", "stop": { "kind": "done" } }),
    ]
}

#[tokio::test]
async fn a_viewer_can_send_nothing() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut sam = setup
        .join(&setup.shop, Role::Collaborator, "Sam", ip(1))
        .await;
    let mut viewer = setup.join(&setup.shop, Role::Viewer, "Vic", ip(2)).await;
    let b = busy(&setup, &mut sam).await;
    for command in send_commands(&setup.shop.id, &b) {
        let refused = viewer.refused(command.clone()).await;
        // `scheduleThread` with a malformed request is refused before the
        // role check can see it; every other command at the role check.
        let expected = if command["method"] == "scheduleThread" {
            "invalid"
        } else {
            "forbidden"
        };
        assert_eq!(refused, expected, "{command}");
    }
    // A viewer may still look.
    viewer
        .call(json!({ "method": "changes", "agentId": b.thread }))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_collaborator_can_approve_administer_or_use_a_shell_for_nothing() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut sam = setup
        .join(&setup.shop, Role::Collaborator, "Sam", ip(1))
        .await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(2))
        .await;
    let b = busy(&setup, &mut sam).await;
    let invite = setup
        .chamber
        .call_as_owner(Command::CreateInvite {
            project: setup.shop.id.clone(),
            role: Role::Viewer,
            label: "Later".into(),
            expires_in: None,
            uses: None,
            admit: None,
            member: None,
        })
        .await
        .unwrap();
    let mut waiting = stranger(&setup, 3).await;
    redeem(&mut waiting, invite["link"].as_str().unwrap())
        .await
        .unwrap();
    let (p, t) = (&setup.shop.id, &b.thread);
    let commands = vec![
        // approve
        json!({ "method": "resolvePermission", "requestId": b.request, "decision": "allowOnce" }),
        json!({ "method": "runWidgetCommand", "agentId": t, "widgetId": "w", "command": "x" }),
        json!({ "method": "discardFileChanges", "agentId": t, "path": "README.md" }),
        json!({ "method": "commit", "agentId": t, "message": "x" }),
        json!({ "method": "merge", "agentId": t }),
        json!({ "method": "deleteArtifact", "agentId": t, "path": "a" }),
        json!({ "method": "moveQueuedToEnd", "agentId": t, "messageId": b.queued }),
        // admin
        json!({ "method": "delete", "agentId": t }),
        json!({ "method": "createInvite", "project": p, "role": "viewer", "label": "x" }),
        json!({ "method": "listInvites", "project": p }),
        json!({ "method": "revokeInvite", "invite": invite["invite"]["id"] }),
        json!({ "method": "admit", "device": waiting.device() }),
        json!({ "method": "deny", "device": waiting.device() }),
        json!({ "method": "setRole", "project": p, "member": sam.member(), "role": "viewer" }),
        json!({ "method": "removeMember", "project": p, "member": sam.member() }),
        json!({ "method": "revokeDevice", "device": sam.device() }),
        json!({ "method": "setProjectPolicy", "project": p, "policy": {} }),
        json!({ "method": "setBudget", "project": p, "daily": 100.0 }),
        json!({ "method": "auditLog", "project": p }),
        // shell
        json!({ "method": "openTerminal", "threadId": t }),
        json!({ "method": "writeProcessInput", "processId": b.process, "text": "rm -rf /\n" }),
        json!({ "method": "resizeProcess", "processId": b.process, "cols": 80, "rows": 24 }),
        // someone else's queued message
        json!({ "method": "cancelQueuedMessage", "agentId": t, "messageId": b.queued }),
        // loosening the agent's permissions
        json!({ "method": "configure", "agentId": t, "options": { "model": "test", "effort": "low", "mode": "fullAuto" } }),
    ];
    for command in commands {
        assert_eq!(ana.refused(command.clone()).await, "forbidden", "{command}");
    }
    // Sam's own queued message is Sam's to cancel.
    sam.call(json!({ "method": "cancelQueuedMessage", "agentId": t, "messageId": b.queued }))
        .await
        .unwrap();
}

#[tokio::test]
async fn nobody_grants_admin_or_owner_without_being_owner_or_changes_their_own_role() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut admin = setup.join(&setup.shop, Role::Viewer, "Ada", ip(1)).await;
    let sam = setup.join(&setup.shop, Role::Viewer, "Sam", ip(2)).await;
    setup
        .chamber
        .call_as_owner(Command::SetRole {
            project: setup.shop.id.clone(),
            member: admin.member(),
            role: Role::Admin,
        })
        .await
        .unwrap();
    let p = &setup.shop.id;
    let owner = setup.chamber.owner().id;
    for role in ["admin", "owner"] {
        let grant =
            json!({ "method": "setRole", "project": p, "member": sam.member(), "role": role });
        assert_eq!(admin.refused(grant).await, "forbidden", "{role}");
        let invite = json!({ "method": "createInvite", "project": p, "role": role, "label": "x" });
        assert_eq!(admin.refused(invite).await, "forbidden", "{role}");
    }
    let own =
        json!({ "method": "setRole", "project": p, "member": admin.member(), "role": "approver" });
    assert_eq!(admin.refused(own).await, "forbidden");
    let demote_owner =
        json!({ "method": "setRole", "project": p, "member": owner, "role": "viewer" });
    assert_eq!(admin.refused(demote_owner).await, "forbidden");
    let remove_owner = json!({ "method": "removeMember", "project": p, "member": owner });
    assert_eq!(admin.refused(remove_owner).await, "forbidden");
    // Up to approver is an admin's to give.
    let grant =
        json!({ "method": "setRole", "project": p, "member": sam.member(), "role": "approver" });
    admin.call(grant).await.unwrap();
    // The owner can't change their own role either.
    let own = Command::SetRole {
        project: p.clone(),
        member: owner,
        role: Role::Viewer,
    };
    assert!(setup.chamber.call_as_owner(own).await.is_err());
}

#[tokio::test]
async fn other_projects_are_not_found_and_by_and_loop_in_a_payload_are_ignored() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    let blog = setup
        .start(&setup.blog, "elsewhere", PermissionMode::AutoEdit)
        .await;
    setup.wait_idle(&blog).await;
    for command in [
        json!({ "method": "readFile", "agentId": blog, "path": "README.md" }),
        json!({ "method": "sendMessage", "agentId": blog, "text": "x", "mode": "steer" }),
        json!({ "method": "listMembers", "project": setup.blog.id }),
        json!({ "method": "createThread", "projectId": setup.blog.id, "prompt": "x",
                "options": { "model": "test", "effort": "low", "mode": "ask" } }),
    ] {
        assert_eq!(ana.refused(command.clone()).await, "not_found", "{command}");
    }

    ana.subscribe(0).await;
    let owner = setup.chamber.owner().id;
    let thread = ana
        .call(json!({
            "method": "createThread", "projectId": setup.shop.id, "prompt": "mine",
            "options": { "model": "test", "effort": "low", "mode": "autoEdit" },
            "by": owner, "loop": owner,
        }))
        .await
        .unwrap();
    let thread = thread.as_str().unwrap().to_owned();
    setup.wait_idle(&thread).await;
    let events: Vec<_> = setup
        .host
        .engine()
        .snapshot()
        .into_iter()
        .filter(|e| e.agent_id == thread)
        .collect();
    assert!(
        events
            .iter()
            .all(|e| e.by.as_deref() != Some(owner.as_str()))
    );
    assert!(events.iter().all(|e| e.loop_owner.is_none()));
    assert!(
        events
            .iter()
            .any(|e| e.by.as_deref() == Some(ana.member().as_str()))
    );
}

#[tokio::test]
async fn a_removed_member_is_closed_at_once_and_refused_after() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut sam = setup
        .join(&setup.shop, Role::Collaborator, "Sam", ip(1))
        .await;
    let key = sam.key.clone();
    sam.subscribe(0).await;
    setup
        .chamber
        .call_as_owner(Command::RemoveMember {
            project: setup.shop.id.clone(),
            member: sam.member(),
        })
        .await
        .unwrap();
    let code = tokio::time::timeout(Duration::from_secs(1), sam.closed())
        .await
        .expect("closed within a second");
    assert_eq!(code, 4003);

    let mut again = Client::open(&setup.chamber, key, ip(1));
    assert_eq!(again.closed().await, 4003);
}

#[tokio::test]
async fn the_hosts_secrets_reach_the_owner_but_never_members() {
    const KEY: &str = "hostprovidersecret-7f3a9c2e1b";
    let setup = Setup::new(Arc::new(Echoes)).await;
    setup
        .host
        .engine()
        .store()
        .update_config(|config| config.api_keys.insert("anthropic".into(), KEY.into()))
        .unwrap();
    let mut sam = setup
        .join(&setup.shop, Role::Collaborator, "Sam", ip(1))
        .await;

    // The owner's own laptop, added with an invite for their own device.
    let owner = setup.chamber.owner().id;
    let laptop_invite = setup
        .chamber
        .call_as_owner(Command::CreateInvite {
            project: setup.shop.id.clone(),
            role: Role::Owner,
            label: "Laptop".into(),
            expires_in: None,
            uses: None,
            admit: None,
            member: Some(owner.clone()),
        })
        .await
        .unwrap();
    let mut laptop = stranger(&setup, 2).await;
    redeem(&mut laptop, laptop_invite["link"].as_str().unwrap())
        .await
        .unwrap();
    setup
        .chamber
        .call_as_owner(Command::Admit {
            device: laptop.device(),
        })
        .await
        .unwrap();
    laptop.wait_for("admitted", |m| m["t"] == "admitted").await;

    sam.subscribe(0).await;
    laptop.subscribe(0).await;
    let thread = setup
        .start(&setup.shop, KEY, PermissionMode::AutoEdit)
        .await;
    setup.wait_idle(&thread).await;
    let (sam_history, _) = sam.subscribe(0).await;
    let (owner_history, _) = laptop.subscribe(0).await;
    let sam_text = Value::Array(sam_history).to_string();
    let owner_text = Value::Array(owner_history).to_string();
    assert!(owner_text.contains(KEY));
    assert!(!sam_text.contains(KEY), "{sam_text}");
    assert!(sam_text.contains("[redacted]"));
    let live = text_of(&sam.drain());
    assert!(!live.contains(KEY), "{live}");

    // A secret file is the admins' to read.
    let read = json!({ "method": "readFile", "agentId": thread, "path": ".env" });
    assert_eq!(sam.refused(read.clone()).await, "forbidden");
    assert!(
        laptop
            .call(read)
            .await
            .unwrap()
            .to_string()
            .contains("hunter2")
    );
    let search = json!({ "method": "searchCode", "agentId": thread, "query": "PASSWORD",
                         "options": { "regex": false, "caseSensitive": false } });
    let hits = sam.call(search).await.unwrap();
    assert!(!hits.to_string().contains(".env"), "{hits}");
}

#[tokio::test]
async fn messages_to_agents_are_rate_limited_per_member() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    let mut sam = setup
        .join(&setup.shop, Role::Collaborator, "Sam", ip(1))
        .await;
    let b = busy(&setup, &mut sam).await;
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(2))
        .await;
    // Thirty a minute, refilled as it goes: the clock stops, so a busy
    // machine sending them slowly doesn't earn Ana another.
    tokio::time::pause();
    let message =
        json!({ "method": "sendMessage", "agentId": b.thread, "text": "more", "mode": "queue" });
    for _ in 0..30 {
        ana.call(message.clone()).await.unwrap();
    }
    let refused = ana.call(message.clone()).await.unwrap_err();
    assert_eq!(refused["code"], "rate_limited");
    assert!(refused["details"]["retryAfterMs"].as_u64().unwrap() > 0);
    // Sam's are his own.
    sam.call(message).await.unwrap();
}

#[tokio::test]
async fn a_turn_is_offered_to_its_author_and_their_lease_is_checked_against_their_role() {
    let setup = Setup::new(Arc::new(Echoes)).await;
    // Turns in the shop run in members' own Muons.
    setup
        .chamber
        .share(&setup.shop.id, crate::protocol::ProjectPolicy::default())
        .unwrap();
    let mut ana = setup
        .join(&setup.shop, Role::Collaborator, "Ana", ip(1))
        .await;
    // The owner's turns run on the host; Ana's message is offered to her.
    let thread = setup
        .start(&setup.shop, "owners-turn", PermissionMode::AutoEdit)
        .await;
    setup.wait_idle(&thread).await;
    let message = json!({ "method": "sendMessage", "agentId": thread, "text": "mine to run", "mode": "queue" });
    ana.call(message).await.unwrap();
    let offer = ana
        .wait_for("a turn offer", |m| {
            m["t"] == "turnOffer" && m["agentId"] == thread
        })
        .await;
    let claim = json!({ "method": "claimTurn", "agentId": thread, "turn": offer["turn"] });
    let claimed = ana.call(claim).await.unwrap();
    let lease = claimed["lease"].as_str().unwrap().to_owned();
    assert!(
        claimed["context"].is_u64(),
        "the context comes as a blob: {claimed}"
    );
    let context = json!({ "method": "turnContext", "lease": lease, "after": 0 });
    ana.call(context.clone()).await.unwrap();

    // Made a viewer, the lease she holds no longer lets her act.
    setup
        .chamber
        .call_as_owner(Command::SetRole {
            project: setup.shop.id.clone(),
            member: ana.member(),
            role: Role::Viewer,
        })
        .await
        .unwrap();
    assert_eq!(ana.refused(context).await, "forbidden");
}
