//! Layout suggestions in a shared project: an agent's reaches every member,
//! and a person's "suggest to everyone" reaches the others with who sent
//! it, stays in the thread for latecomers, and needs at least the
//! commenter role. Nobody's layout is touched: each Muon only offers it.

use std::sync::Arc;

use serde_json::{Value, json};

use super::chamber::{Setup, ip};
use super::{ScriptedRun, calling, say};
use crate::chamber::{ChamberError, ErrorCode};
use crate::protocol::{LayoutNode, LayoutSpec, PermissionMode, Role};
use crate::runners::Command;

fn is_event(item: &Value, thread: &str, kind: &str) -> bool {
    item["t"] == "event"
        && item["envelope"]["agentId"] == thread
        && item["envelope"]["event"]["type"] == kind
}

/// Review: the changes wide beside the thread.
fn review() -> Value {
    json!({ "main": { "split": "row", "children": [
        { "panels": ["thread"] },
        { "panels": ["changes"], "size": 0.6 }
    ] } })
}

#[tokio::test]
async fn layout_suggestions_reach_everyone_and_people_who_may_comment_make_them() {
    // The thread's agent suggests the Review profile once; title calls get text.
    let model = Arc::new(ScriptedRun::new(|request, steps| {
        let offered = request.tools.iter().any(|t| t["name"] == "suggest_layout");
        if offered && steps == 0 {
            calling(
                "s1",
                "suggest_layout",
                json!({ "profile": "review", "reason": "Reviewing the branch." }),
            )
        } else {
            say("Done.")
        }
    }));
    let setup = Setup::new(model).await;
    let mut ana = setup.join(&setup.shop, Role::Commenter, "Ana", ip(1)).await;
    let mut kim = setup.join(&setup.shop, Role::Viewer, "Kim", ip(2)).await;
    ana.subscribe(0).await;
    kim.subscribe(0).await;
    let thread = setup
        .start(&setup.shop, "review the branch", PermissionMode::AutoEdit)
        .await;
    setup.wait_idle(&thread).await;

    // The agent's suggestion is a thread event: every member's Muon gets it.
    for client in [&mut ana, &mut kim] {
        let item = client
            .wait_for("the agent's suggestion", |m| {
                is_event(m, &thread, "layoutSuggested")
            })
            .await;
        let suggestion = &item["envelope"]["event"]["suggestion"];
        assert_eq!(suggestion["profile"], "muon.layouts/review");
        assert_eq!(suggestion["reason"], "Reviewing the branch.");
    }

    // Ana suggests her own layout to everyone; Kim's Muon hears it was her.
    let share = json!({ "method": "shareLayout", "agentId": thread, "title": "  Review\n", "spec": review() });
    ana.call(share.clone()).await.unwrap();
    let shared = kim
        .wait_for("Ana's suggestion", |m| is_event(m, &thread, "layoutShared"))
        .await;
    assert_eq!(shared["envelope"]["by"], ana.member());
    let suggestion = &shared["envelope"]["event"]["suggestion"];
    assert_eq!(suggestion["title"], "Review");
    assert_eq!(suggestion["reason"], "");
    let spec: LayoutSpec = serde_json::from_value(suggestion["spec"].clone()).unwrap();
    let LayoutNode::Split(split) = &spec.main else {
        panic!("a split: {spec:?}")
    };
    assert_eq!(split.children.len(), 2);

    // A viewer receives suggestions but makes none.
    assert_eq!(kim.refused(share.clone()).await, "forbidden");
    // One at a time: each stays on everyone's screen until they answer it.
    assert_eq!(ana.refused(share).await, "rate_limited");
    // A layout that doesn't hold together is refused.
    let refused = setup
        .chamber
        .call_as_owner(Command::ShareLayout {
            agent_id: thread.clone(),
            title: "Threads".into(),
            spec: serde_json::from_value(json!({ "main": { "panels": ["threads"] } })).unwrap(),
        })
        .await
        .unwrap_err();
    let refused = refused.downcast_ref::<ChamberError>().unwrap();
    assert_eq!(refused.code, ErrorCode::Invalid);
    assert!(
        refused
            .message
            .contains("Threads always stays in the sidebar")
    );

    // Someone who joins later finds both in the thread.
    let mut sam = setup.join(&setup.shop, Role::Viewer, "Sam", ip(3)).await;
    let (items, _) = sam.subscribe(0).await;
    assert!(
        items
            .iter()
            .any(|i| is_event(i, &thread, "layoutSuggested"))
    );
    assert!(
        items
            .iter()
            .any(|i| is_event(i, &thread, "layoutShared") && i["envelope"]["by"] == ana.member()),
        "{items:#?}"
    );
}
