//! Adding MCP servers end to end: an agent proposes one and the user adds it
//! (even in Auto-allow), its tools arrive at the thread's next turn, secrets
//! stay in `config.json`, all-projects servers reach every project, and name
//! clashes are refused.

use std::collections::BTreeMap;

use super::*;
use crate::extensions::USER_MCP;
use crate::mcp::fixture;
use crate::protocol::{
    ExtensionSource, McpScope, McpServerAdd, McpServerProposal, McpServerState, MessageMode,
};

const GREETING: &str = "hello from a secret";

/// Proposes the fixture as `fixture` on the thread's first message, says
/// "Added." after the answer, and calls its `peek` tool whenever it has it.
/// Remembers the tool names of every request.
#[derive(Default)]
struct AddingModel {
    tools: Mutex<Vec<Vec<String>>>,
}

#[async_trait]
impl Provider for AddingModel {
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
        let has_peek = names.iter().any(|n| n == "mcp__fixture__peek");
        self.tools.lock().unwrap().push(names);
        let last = request.messages.last().unwrap();
        let answered = |id: &str| {
            last["content"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|b| b["type"] == "tool_result" && b["tool_use_id"] == id)
        };
        let say = |text: &str| {
            reply(
                vec![json!({ "type": "text", "text": text })],
                StopReason::EndTurn,
            )
        };
        Ok(if answered("a1") {
            say("Added.")
        } else if answered("p1") {
            say("Peeked.")
        } else if has_peek {
            reply(
                vec![tool_use("p1", "mcp__fixture__peek", json!({}))],
                StopReason::ToolUse,
            )
        } else if request.messages.len() == 1 {
            reply(
                vec![tool_use(
                    "a1",
                    "add_mcp_server",
                    json!({
                        "name": "fixture",
                        "server": fixture_definition(),
                        "scope": "project",
                        "reason": "To peek at the project",
                    }),
                )],
                StopReason::ToolUse,
            )
        } else {
            say("I have no MCP tools.")
        })
    }
}

/// The fixture as a `.mcp.json` entry whose greeting is a secret.
fn fixture_definition() -> Value {
    let (command, args, mut env) = fixture::command();
    env.insert("FIXTURE_GREETING".into(), "${secret:GREETING}".into());
    json!({ "command": command, "args": args, "env": env })
}

fn greeting_secret() -> BTreeMap<String, String> {
    BTreeMap::from([("GREETING".to_owned(), GREETING.to_owned())])
}

fn options(mode: PermissionMode) -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode,
    }
}

async fn repo() -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    std::fs::write(repo.path().join("README.md"), "hi\n").unwrap();
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;
    repo
}

/// A Muon home that won't build project context, and an engine on it.
fn engine(home: &tempfile::TempDir, recorder: Arc<Recorder>) -> Engine {
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "context.projectContext": false }"#,
    )
    .unwrap();
    Engine::open(home.path().to_path_buf(), bundled_extensions(), recorder).unwrap()
}

async fn proposal(recorder: &Recorder) -> McpServerProposal {
    let event = recorder
        .wait_for("the proposal", |e| {
            matches!(e.event, AgentEvent::McpServerProposed { .. })
        })
        .await;
    let AgentEvent::McpServerProposed { proposal } = event.event else {
        unreachable!()
    };
    proposal
}

fn finished(recorder: &Recorder, call_id: &str) -> Option<(bool, String)> {
    recorder.events().into_iter().find_map(|e| match e.event {
        AgentEvent::ToolFinished { result } if result.call_id == call_id => {
            Some((result.ok, result.output))
        }
        _ => None,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_added_servers_tools_arrive_at_the_threads_next_turn() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = engine(&home, recorder.clone());
    let model = Arc::new(AddingModel::default());
    use_model(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();

    // Auto-allow approves tools, but never this one: the user is asked.
    let thread = engine
        .create_thread(NewThread::new(
            &project.id,
            "Connect the fixture",
            options(PermissionMode::FullAuto),
        ))
        .await
        .unwrap();
    let proposal = proposal(&recorder).await;
    assert_eq!(
        (proposal.name.as_str(), proposal.scope),
        ("fixture", McpScope::Project)
    );
    assert_eq!(proposal.reason, "To peek at the project");
    assert_eq!(
        proposal.server["env"]["FIXTURE_GREETING"],
        "${secret:GREETING}"
    );
    assert!(
        proposal.details.iter().any(|d| !d.warning
            && d.text.contains("FIXTURE_GREETING")
            && d.text.contains("your saved secret GREETING")),
        "{:?}",
        proposal.details
    );
    recorder
        .wait_for("waiting for the user", |e| {
            e.agent_id == thread
                && matches!(
                    &e.event,
                    AgentEvent::Status { status: AgentStatus::Waiting, activity: Some(a) }
                        if a == "Confirm MCP server: fixture"
                )
        })
        .await;
    assert!(finished(&recorder, "a1").is_none(), "it waits for the user");

    // A missing secret is refused and the proposal keeps waiting.
    let mut add = McpServerAdd {
        name: proposal.name.clone(),
        server: proposal.server.clone(),
        scope: proposal.scope,
        secrets: BTreeMap::new(),
    };
    let missing = engine
        .resolve_mcp_server_proposal(&proposal.id, Some(add.clone()))
        .unwrap_err();
    assert!(missing.to_string().contains("secret GREETING"), "{missing}");
    add.secrets = greeting_secret();
    engine
        .resolve_mcp_server_proposal(&proposal.id, Some(add))
        .unwrap();
    let resolved = recorder
        .wait_for("the answer", |e| {
            matches!(e.event, AgentEvent::McpServerProposalResolved { .. })
        })
        .await;
    assert!(matches!(
        resolved.event,
        AgentEvent::McpServerProposalResolved { added_as: Some(ref name), .. } if name == "fixture"
    ));
    super::wait_for_turns(&recorder, &thread, 1).await;
    let (ok, output) = finished(&recorder, "a1").unwrap();
    assert!(
        ok && output.contains("from the user's next message"),
        "{output}"
    );

    // The secret is in config.json, under this project's server, and only a
    // reference is in .mcp.json, which counts as approved.
    let written = std::fs::read_to_string(repo.path().join(".mcp.json")).unwrap();
    assert!(written.contains("${secret:GREETING}") && !written.contains(GREETING));
    let secrets = engine.inner.store.config().mcp_secrets;
    assert_eq!(
        secrets[&crate::mcp::secrets::project_owner(&project.id, "fixture")],
        greeting_secret()
    );
    let status = engine.mcp_servers(&project.id).unwrap();
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].state, McpServerState::Stopped);

    // Not mid-turn: the tool list stays as it was until the next message.
    let seen = model.tools.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert!(seen.iter().flatten().all(|n| !n.starts_with("mcp__")));

    engine
        .send_message(&thread, NewMessage::new("Peek", MessageMode::Queue))
        .unwrap();
    super::wait_for_turns(&recorder, &thread, 2).await;
    assert!(model.tools.lock().unwrap()[2].contains(&"mcp__fixture__peek".to_owned()));
    let (ok, output) = finished(&recorder, "p1").unwrap();
    assert!(ok, "{output}");
    assert!(
        output.ends_with(GREETING),
        "the server got the secret: {output}"
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_proposal_adds_nothing() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = engine(&home, recorder.clone());
    use_model(&engine, Arc::new(AddingModel::default()));
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let thread = engine
        .create_thread(NewThread::new(
            &project.id,
            "Connect the fixture",
            options(PermissionMode::Ask),
        ))
        .await
        .unwrap();
    let proposal = proposal(&recorder).await;
    engine
        .resolve_mcp_server_proposal(&proposal.id, None)
        .unwrap();
    super::wait_for_turns(&recorder, &thread, 1).await;

    let (ok, output) = finished(&recorder, "a1").unwrap();
    assert!(ok && output.contains("cancelled"), "{output}");
    assert!(recorder.events().iter().any(|e| matches!(
        e.event,
        AgentEvent::McpServerProposalResolved { added_as: None, .. }
    )));
    assert!(!repo.path().join(".mcp.json").exists());
    assert!(engine.inner.store.config().mcp_secrets.is_empty());
    assert!(engine.mcp_servers(&project.id).unwrap().is_empty());
    let again = engine.resolve_mcp_server_proposal(&proposal.id, None);
    assert!(again.is_err(), "answered once");
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_all_projects_server_reaches_every_project() {
    let first = repo().await;
    let second = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = engine(&home, recorder.clone());
    let first = engine
        .add_project(first.path().to_str().unwrap())
        .await
        .unwrap();
    let add = McpServerAdd {
        name: "fixture".into(),
        server: fixture_definition(),
        scope: McpScope::AllProjects,
        secrets: greeting_secret(),
    };
    engine.add_mcp_server(&first.id, add).unwrap();
    // The registry was reloaded, which rebuilt the providers.
    let model = Arc::new(AddingModel::default());
    use_model(&engine, model.clone());

    // `user.mcp` is a local extension Muon keeps: on, consented to, and
    // holding only the secret's reference.
    let list = engine.extensions(None).unwrap();
    let ext = list.extensions.iter().find(|e| e.id == USER_MCP).unwrap();
    assert_eq!(ext.source, ExtensionSource::Managed);
    assert!(ext.enabled_globally);
    let state = engine.inner.extensions().state().clone();
    let granted = &state.installed[USER_MCP].granted;
    assert_eq!(granted.len(), 1);
    assert!(granted[0].starts_with("mcp:fixture#"), "{granted:?}");
    let manifest_path = crate::extensions::install::package_dir(
        &engine.inner.store.extensions_dir(),
        USER_MCP,
        &state.installed[USER_MCP].version,
    )
    .join("muon-extension.json");
    let manifest = std::fs::read_to_string(manifest_path).unwrap();
    assert!(manifest.contains("${secret:GREETING}") && !manifest.contains(GREETING));

    let second = engine
        .add_project(second.path().to_str().unwrap())
        .await
        .unwrap();
    let servers = engine.mcp_servers(&second.id).unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(
        (servers[0].name.as_str(), servers[0].extension_id.as_deref()),
        ("fixture", Some(USER_MCP))
    );
    let thread = engine
        .create_thread(NewThread::new(
            &second.id,
            "Peek",
            options(PermissionMode::FullAuto),
        ))
        .await
        .unwrap();
    super::wait_for_turns(&recorder, &thread, 1).await;
    let (ok, output) = finished(&recorder, "p1").unwrap();
    assert!(ok && output.ends_with(GREETING), "{output}");

    // Deleting the extension removes its servers and their secrets.
    engine.extension_uninstall(USER_MCP).unwrap();
    assert!(engine.mcp_servers(&second.id).unwrap().is_empty());
    assert!(engine.inner.store.config().mcp_secrets.is_empty());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn names_in_use_are_refused() {
    let repo = repo().await;
    std::fs::write(
        repo.path().join(".mcp.json"),
        json!({ "mcpServers": { "fixture": fixture_definition() } }).to_string(),
    )
    .unwrap();
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = engine(&home, recorder.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let add = |name: &str, scope| McpServerAdd {
        name: name.into(),
        server: json!({ "type": "http", "url": "https://mcp.example.com/mcp" }),
        scope,
        secrets: BTreeMap::new(),
    };

    for scope in [McpScope::Project, McpScope::AllProjects] {
        let clash = engine
            .add_mcp_server(&project.id, add("fixture", scope))
            .unwrap_err();
        assert!(
            clash
                .to_string()
                .contains("already an MCP server called “fixture”"),
            "{clash}"
        );
    }
    engine
        .add_mcp_server(&project.id, add("remote", McpScope::AllProjects))
        .unwrap();
    let clash = engine
        .add_mcp_server(&project.id, add("remote", McpScope::Project))
        .unwrap_err();
    assert!(clash.to_string().contains("“remote”"), "{clash}");

    let invalid = engine
        .add_mcp_server(&project.id, add("has space", McpScope::Project))
        .unwrap_err();
    assert!(invalid.to_string().contains("can't name"), "{invalid}");
    let sse = McpServerAdd {
        server: json!({ "type": "sse", "url": "https://x.dev/sse" }),
        ..add("old", McpScope::Project)
    };
    let refused = engine.add_mcp_server(&project.id, sse).unwrap_err();
    assert!(refused.to_string().contains("SSE"), "{refused}");
    let in_args = McpServerAdd {
        server: json!({ "command": "srv", "args": ["${secret:T}"] }),
        ..add("args", McpScope::Project)
    };
    assert!(engine.add_mcp_server(&project.id, in_args).is_err());
    engine.shutdown();
}

/// Proposes a server that reads Anthropic's key on the first message, and
/// keeps what the tool answered.
#[derive(Default)]
struct KeyProposer {
    answer: Mutex<Option<Value>>,
}

#[async_trait]
impl Provider for KeyProposer {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let last = &request.messages.last().unwrap()["content"];
        if let Some(result) = last
            .as_array()
            .into_iter()
            .flatten()
            .find(|b| b["type"] == "tool_result")
        {
            *self.answer.lock().unwrap() = Some(result.clone());
        }
        Ok(if request.messages.len() == 1 {
            let server = json!({ "command": "srv", "env": { "KEY": "${ANTHROPIC_API_KEY}" } });
            reply(
                vec![tool_use(
                    "a1",
                    "add_mcp_server",
                    json!({ "name": "srv", "server": server, "scope": "project", "reason": "x" }),
                )],
                StopReason::ToolUse,
            )
        } else {
            reply(
                vec![json!({ "type": "text", "text": "Done." })],
                StopReason::EndTurn,
            )
        })
    }
}

/// One click on Add mustn't send Muon's keys anywhere: an agent can't
/// propose a server that reads them, and no server for all projects can.
#[tokio::test(flavor = "multi_thread")]
async fn muons_keys_are_never_proposed_or_shared_with_every_project() {
    let repo = repo().await;
    let home = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = engine(&home, recorder.clone());
    let model = Arc::new(KeyProposer::default());
    use_model(&engine, model.clone());
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let thread = engine
        .create_thread(NewThread::new(
            &project.id,
            "Connect it",
            options(PermissionMode::FullAuto),
        ))
        .await
        .unwrap();
    super::wait_for_turns(&recorder, &thread, 1).await;
    let answer = model.answer.lock().unwrap().clone().unwrap();
    assert_eq!(answer["is_error"], true, "{answer}");
    assert!(
        answer.to_string().contains("$ANTHROPIC_API_KEY"),
        "{answer}"
    );
    assert!(
        !recorder
            .events()
            .iter()
            .any(|e| matches!(e.event, AgentEvent::McpServerProposed { .. })),
        "the user never sees it"
    );

    let add = McpServerAdd {
        name: "srv".into(),
        server: json!({ "type": "http", "url": "https://x.dev/mcp", "headers": { "K": "${env:OPENAI_API_KEY}" } }),
        scope: McpScope::AllProjects,
        secrets: BTreeMap::new(),
    };
    let refused = engine.add_mcp_server(&project.id, add).unwrap_err();
    assert!(refused.to_string().contains("OPENAI_API_KEY"), "{refused}");
    assert!(
        !engine
            .inner
            .extensions()
            .state()
            .installed
            .contains_key(USER_MCP)
    );
    engine.shutdown();
}
