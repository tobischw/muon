//! An agent suggests a layout: the suggestion is a persisted event that
//! replays after a restart, a repeat is refused, and nothing is applied.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::{Recorder, ScriptedRun, bundled_extensions, calling, is_idle, say, use_model};
use crate::engine::{Engine, NewThread};
use crate::protocol::{
    AgentEvent, AgentOptions, Effort, LayoutNode, LayoutSuggestion, PanelRef, PermissionMode,
};

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_suggests_layouts_without_applying_them() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false, "threads.autoTitle": false }"#,
    )
    .unwrap();
    let offered = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = offered.clone();
    let model = Arc::new(ScriptedRun::new(move |request, steps| {
        if steps == 0 {
            let names = request.tools.iter().filter_map(|t| t["name"].as_str());
            *seen.lock().unwrap() = names.map(str::to_owned).collect();
        }
        match steps {
            0 => calling(
                "s1",
                "suggest_layout",
                json!({ "profile": "website", "reason": "The dev server is up on 5173." }),
            ),
            1 => calling(
                "s2",
                "suggest_layout",
                json!({ "profile": "muon.layouts/website", "reason": "Again." }),
            ),
            2 => calling(
                "s3",
                "suggest_layout",
                json!({ "spec": { "main": { "panels": ["threads"] } }, "reason": "Threads in the middle." }),
            ),
            3 => calling(
                "s4",
                "suggest_layout",
                json!({
                    "title": "Browser and logs",
                    "spec": { "main": { "split": "row", "children": [
                        { "panels": ["thread"], "size": 0.5 },
                        { "panels": [{ "browser": "http://localhost:5173" }, "processes"] }
                    ] } },
                    "reason": "Watch the page and the server log together."
                }),
            ),
            _ => say("Done."),
        }
    }));
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(
            &project.id,
            "Build the landing page",
            options,
        ))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;

    // The tool is offered, with the bundled profiles named in it.
    assert!(
        offered
            .lock()
            .unwrap()
            .iter()
            .any(|n| n == "suggest_layout")
    );

    // Two suggestions: the profile once, then the agent's own spec.
    let suggestions: Vec<LayoutSuggestion> = recorder
        .events()
        .into_iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match e.event {
            AgentEvent::LayoutSuggested { suggestion } => Some(suggestion),
            _ => None,
        })
        .collect();
    assert_eq!(suggestions.len(), 2, "{suggestions:?}");
    assert_eq!(suggestions[0].id, "s1");
    assert_eq!(
        suggestions[0].profile.as_deref(),
        Some("muon.layouts/website")
    );
    assert_eq!(suggestions[0].title, "Website");
    assert_eq!(suggestions[0].reason, "The dev server is up on 5173.");
    assert_eq!(suggestions[1].title, "Browser and logs");
    let Some(LayoutNode::Split(split)) = suggestions[1].spec.as_ref().map(|s| &s.main) else {
        panic!("a split")
    };
    let LayoutNode::Group(side) = &split.children[1] else {
        panic!("a group")
    };
    assert_eq!(
        side.panels[0],
        PanelRef::Browser {
            browser: "http://localhost:5173".into()
        }
    );

    // The model heard that nothing changed, that the repeat was refused, and
    // what was wrong with the bad spec.
    let last = model.requests().last().cloned().unwrap();
    let messages: Vec<Value> = serde_json::from_str(&last).unwrap();
    let result_of = |id: &str| {
        messages
            .iter()
            .filter_map(|m| m["content"].as_array())
            .flatten()
            .find(|b| b["type"] == "tool_result" && b["tool_use_id"] == id)
            .cloned()
            .unwrap()
    };
    let text = |id: &str| result_of(id)["content"].to_string();
    assert_eq!(result_of("s1")["is_error"], false);
    assert!(text("s1").contains("nothing changed"), "{}", text("s1"));
    assert_eq!(result_of("s2")["is_error"], true);
    assert!(text("s2").contains("already suggested"), "{}", text("s2"));
    assert_eq!(result_of("s3")["is_error"], true);
    assert!(
        text("s3").contains("Threads always stays in the sidebar"),
        "{}",
        text("s3")
    );
    assert_eq!(result_of("s4")["is_error"], false);

    // The suggestions are persisted, so they replay after a restart.
    engine.shutdown();
    drop(engine);
    let reopened = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    let replayed: Vec<String> = reopened
        .snapshot()
        .into_iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match e.event {
            AgentEvent::LayoutSuggested { suggestion } => Some(suggestion.id),
            _ => None,
        })
        .collect();
    assert_eq!(replayed, ["s1", "s4"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_setting_turns_the_tool_off() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false, "threads.autoTitle": false,
             "workspace.layoutSuggestions": false }"#,
    )
    .unwrap();
    let offered = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = offered.clone();
    let model = Arc::new(ScriptedRun::new(move |request, _| {
        let names = request.tools.iter().filter_map(|t| t["name"].as_str());
        *seen.lock().unwrap() = names.map(str::to_owned).collect();
        say("Done.")
    }));
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, model);
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Hello", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    let names = offered.lock().unwrap().clone();
    assert!(!names.is_empty() && !names.iter().any(|n| n == "suggest_layout"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_projects_files_point_at_a_profile() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "context.projectContext": false }"#,
    )
    .unwrap();
    std::fs::write(repo.path().join("vite.config.ts"), "export default {}").unwrap();
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();

    let ui = engine.extension_contributions(Some(&project.id)).unwrap();
    let ids: Vec<&str> = ui.layout_profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "muon.layouts/website",
            "muon.layouts/game",
            "muon.layouts/backend",
            "muon.layouts/review",
            "muon.layouts/writing",
            "muon.layouts/agents",
        ]
    );
    assert_eq!(ui.layout_suggestions, ["muon.layouts/website"]);
    // Without a project there is nothing to look at.
    assert!(
        engine
            .extension_contributions(None)
            .unwrap()
            .layout_suggestions
            .is_empty()
    );
}
