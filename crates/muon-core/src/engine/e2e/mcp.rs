//! MCP end to end: a server from the project's `.mcp.json` runs only once
//! approved, a scripted model calls its tools, and permission prompts follow
//! the project's rules.

use std::path::Path;

use super::*;
use crate::mcp::fixture;
use crate::protocol::{McpServerState, McpTransport};

/// Calls the fixture's tools when it has them, and remembers what it saw.
#[derive(Default)]
struct McpModel {
    /// The tool names of each request.
    tools: Mutex<Vec<Vec<String>>>,
    /// The tool results it was sent, as they arrived.
    results: Mutex<Vec<Value>>,
}

#[async_trait]
impl Provider for McpModel {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let names: Vec<String> = request
            .tools
            .iter()
            .filter_map(|t| t["name"].as_str().map(str::to_owned))
            .collect();
        let has_mcp = names.iter().any(|n| n == "mcp__fixture__echo");
        self.tools.lock().unwrap().push(names);
        if let Some(last) = request.messages.last().filter(|m| m["role"] == "user") {
            self.results.lock().unwrap().extend(
                last["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|block| block["type"] == "tool_result")
                    .cloned(),
            );
        }
        let assistant_turns = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        let call = |id: &str, name: &str, input: Value| {
            reply(vec![tool_use(id, name, input)], StopReason::ToolUse)
        };
        Ok(match (has_mcp, assistant_turns) {
            (true, 0) => call("m1", "mcp__fixture__echo", json!({ "text": "hi" })),
            (true, 1) => call("m2", "mcp__fixture__echo", json!({ "text": "again" })),
            (true, 2) => call("m3", "mcp__fixture__image", json!({})),
            _ => reply(
                vec![json!({ "type": "text", "text": "Done." })],
                StopReason::EndTurn,
            ),
        })
    }
}

/// A git repository whose `.mcp.json` runs the fixture as `fixture`, and a
/// Muon home that won't build project context.
async fn project_with_fixture_server() -> (tempfile::TempDir, tempfile::TempDir) {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    let (command, args, env) = fixture::command();
    let config =
        json!({ "mcpServers": { "fixture": { "command": command, "args": args, "env": env } } });
    std::fs::write(repo.path().join(".mcp.json"), config.to_string()).unwrap();
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "context.projectContext": false }"#,
    )
    .unwrap();
    (repo, home)
}

fn options(mode: PermissionMode) -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode,
    }
}

/// The seq of the first event matching `predicate`, waiting for it.
async fn seq_of(recorder: &Recorder, what: &str, predicate: impl Fn(&Envelope) -> bool) -> u64 {
    recorder.wait_for(what, predicate).await.seq
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scripted_model_calls_an_approved_project_server() {
    let (repo, home) = project_with_fixture_server().await;
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(McpModel::default());
    use_model(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();

    // Listed, but it doesn't run until approved.
    let servers = engine.mcp_servers(&project.id).unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(
        (servers[0].name.as_str(), servers[0].extension_id.as_deref()),
        ("fixture", None)
    );
    assert_eq!(servers[0].transport, McpTransport::Stdio);
    assert!(servers[0].target.contains("mcp::fixture::serve_when_asked"));
    assert!(
        servers[0].target.starts_with("FIXTURE_GREETING="),
        "{}",
        servers[0].target
    );
    assert_eq!(servers[0].state, McpServerState::NeedsApproval);
    engine
        .set_mcp_server_approval(&project.id, "fixture", true)
        .unwrap();
    assert_eq!(
        engine.mcp_servers(&project.id).unwrap()[0].state,
        McpServerState::Stopped
    );

    let thread = engine
        .create_thread(NewThread::new(
            &project.id,
            "Use the fixture",
            options(PermissionMode::Ask),
        ))
        .await
        .unwrap();

    // MCP tools always ask in Ask mode, offering to allow that one tool.
    let first = recorder
        .wait_for("echo permission", |e| {
            matches!(&e.event, AgentEvent::PermissionRequested { request } if request.tool == "mcp__fixture__echo")
        })
        .await;
    let AgentEvent::PermissionRequested { request } = first.event else {
        unreachable!()
    };
    assert_eq!(
        request.suggested_rule.as_deref(),
        Some("mcp__fixture__echo")
    );
    assert_eq!(request.title, "echo (fixture MCP)");
    assert_eq!(request.detail.as_deref(), Some(r#"{"text":"hi"}"#));
    engine
        .resolve_permission(&request.id, PermissionDecision::AllowAlways)
        .unwrap();

    // The second echo doesn't ask; the image tool does.
    let second = recorder
        .wait_for("image permission", |e| {
            matches!(&e.event, AgentEvent::PermissionRequested { request } if request.tool == "mcp__fixture__image")
        })
        .await;
    let AgentEvent::PermissionRequested { request } = second.event else {
        unreachable!()
    };
    engine
        .resolve_permission(&request.id, PermissionDecision::AllowOnce)
        .unwrap();
    let image_done = seq_of(
        &recorder,
        "image result",
        |e| matches!(&e.event, AgentEvent::ToolFinished { result } if result.call_id == "m3"),
    )
    .await;
    seq_of(&recorder, "the turn's end", |e| {
        e.seq > image_done
            && e.agent_id == thread
            && matches!(
                e.event,
                AgentEvent::Status {
                    status: AgentStatus::Idle,
                    ..
                }
            )
    })
    .await;

    let events = recorder.events();
    let prompts = events
        .iter()
        .filter(|e| matches!(e.event, AgentEvent::PermissionRequested { .. }))
        .count();
    assert_eq!(prompts, 2);
    let finished: Vec<(String, bool, String)> = events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::ToolFinished { result } => {
                Some((result.call_id.clone(), result.ok, result.output.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        finished,
        [
            ("m1".into(), true, "hi".into()),
            ("m2".into(), true, "again".into()),
            ("m3".into(), true, "a pixel".into())
        ]
    );
    assert_eq!(
        engine.inner.store.rules(&project.id).tools,
        ["mcp__fixture__echo"]
    );

    // The model saw the tools, and the image came back as an image block.
    assert!(model.tools.lock().unwrap()[0].contains(&"mcp__fixture__image".to_owned()));
    let results = model.results.lock().unwrap().clone();
    assert_eq!(results[0]["content"], "hi");
    assert_eq!(results[2]["content"][1]["type"], "image");
    assert_eq!(
        results[2]["content"][1]["source"]["data"],
        fixture::PIXEL_PNG
    );

    let McpServerState::Running { tools } = &engine.mcp_servers(&project.id).unwrap()[0].state
    else {
        panic!("the fixture should be running");
    };
    assert_eq!(tools.len(), 5);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn unapproved_project_servers_only_get_a_notice() {
    let (repo, home) = project_with_fixture_server().await;
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let model = Arc::new(McpModel::default());
    use_model(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();

    let thread = engine
        .create_thread(NewThread::new(
            &project.id,
            "Hello",
            options(PermissionMode::FullAuto),
        ))
        .await
        .unwrap();
    let notice = recorder
        .wait_for("approval notice", |e| {
            e.agent_id == thread && matches!(&e.event, AgentEvent::ApprovalsPending { message } if message.contains("approval"))
        })
        .await;
    let AgentEvent::ApprovalsPending { message } = notice.event else {
        unreachable!()
    };
    assert!(
        message.contains("waiting for your approval: fixture."),
        "{message}"
    );
    recorder
        .wait_for("the turn's end", |e| {
            e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    let seen = model.tools.lock().unwrap().clone();
    assert!(
        seen[0].iter().all(|name| !name.starts_with("mcp__")),
        "{seen:?}"
    );

    engine
        .set_mcp_server_approval(&project.id, "fixture", false)
        .unwrap();
    assert_eq!(
        engine.mcp_servers(&project.id).unwrap()[0].state,
        McpServerState::Denied
    );
    let error = engine
        .set_mcp_server_approval(&project.id, "nope", true)
        .unwrap_err();
    assert!(error.to_string().contains("no server called nope"));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn extension_servers_run_their_read_only_tools_without_asking() {
    let (repo, home) = project_with_fixture_server().await;
    std::fs::remove_file(repo.path().join(".mcp.json")).unwrap();
    let extension = tempfile::tempdir().unwrap();
    let (command, args, env) = fixture::command();
    let manifest = json!({
        "manifestVersion": 1,
        "id": "acme.fixture",
        "version": "1.0.0",
        "engines": { "muon": ">=0.1.0" },
        "displayName": "Fixture",
        "description": "The test MCP server.",
        "categories": ["tools"],
        "publisher": { "displayName": "Acme" },
        "contributes": { "mcpServers": { "fixture": {
            "command": command, "args": args, "env": env, "readOnlyTools": ["echo"],
        } } },
    });
    std::fs::write(
        extension.path().join("muon-extension.json"),
        manifest.to_string(),
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    engine
        .extension_add_dev(extension.path().to_str().unwrap())
        .unwrap();
    // After linking: a reload rebuilds the providers.
    use_model(&engine, Arc::new(McpModel::default()));

    let servers = engine.mcp_servers(&project.id).unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].extension_id.as_deref(), Some("acme.fixture"));
    assert_eq!(servers[0].state, McpServerState::Stopped);

    let thread = engine
        .create_thread(NewThread::new(
            &project.id,
            "Use the fixture",
            options(PermissionMode::Ask),
        ))
        .await
        .unwrap();
    // Both echo calls run without asking; only the image tool asks.
    let asked = recorder
        .wait_for("a permission request", |e| {
            matches!(e.event, AgentEvent::PermissionRequested { .. })
        })
        .await;
    let AgentEvent::PermissionRequested { request } = asked.event else {
        unreachable!()
    };
    assert_eq!(request.tool, "mcp__fixture__image");
    engine
        .resolve_permission(&request.id, PermissionDecision::Deny)
        .unwrap();
    recorder
        .wait_for("the turn's end", |e| {
            e.seq > asked.seq
                && e.agent_id == thread
                && matches!(
                    e.event,
                    AgentEvent::Status {
                        status: AgentStatus::Idle,
                        ..
                    }
                )
        })
        .await;
    let echoes = recorder
        .events()
        .into_iter()
        .filter(|e| matches!(&e.event, AgentEvent::ToolFinished { result } if result.ok && result.call_id != "m3"))
        .count();
    assert_eq!(echoes, 2);
    assert!(matches!(
        engine.mcp_servers(&project.id).unwrap()[0].state,
        McpServerState::Running { .. }
    ));

    // Disabling the extension stops its server.
    engine
        .extension_set_enabled("acme.fixture", false, None)
        .unwrap();
    assert!(engine.mcp_servers(&project.id).unwrap().is_empty());
    assert!(engine.inner.mcp.states(Path::new(&project.path)).is_empty());
    engine.shutdown();
}
