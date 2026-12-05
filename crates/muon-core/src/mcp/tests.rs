//! The MCP client against a real stdio server (see `fixture`).

use std::time::Duration;

use serde_json::json;

use super::*;
use crate::tools::{Access, ToolContext, ToolOutput};

/// A manager whose events the test can read.
fn manager() -> (McpManager, mpsc::UnboundedReceiver<ServerEvent>) {
    let (events, received) = mpsc::unbounded_channel();
    (McpManager::new(events), received)
}

async fn call(
    tools: &[Arc<dyn Tool>],
    name: &str,
    input: serde_json::Value,
    ctx: &ToolContext,
) -> ToolOutput {
    let tool = tools.iter().find(|t| t.name() == name).expect(name);
    tool.run(input, ctx).await
}

fn problems(events: &mut mpsc::UnboundedReceiver<ServerEvent>) -> Vec<String> {
    std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            ServerEvent::Problem { message, .. } => Some(message),
            ServerEvent::StatusChanged { .. } => None,
        })
        .collect()
}

#[tokio::test]
async fn lists_and_calls_tools() {
    let project = tempfile::tempdir().unwrap();
    let ctx = ToolContext::in_dir(project.path());
    let (mcp, _events) = manager();
    let tools = mcp.tools(project.path(), &[fixture::spec("fixture")]).await;

    let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
    assert_eq!(
        names,
        [
            "mcp__fixture__echo",
            "mcp__fixture__image",
            "mcp__fixture__fail",
            "mcp__fixture__crash",
            "mcp__fixture__peek"
        ]
    );
    let echo = &tools[0];
    assert_eq!(echo.description(), "Echo the text back.");
    assert_eq!(echo.input_schema()["properties"]["text"]["type"], "string");
    // Only the manifest's `readOnlyTools` skip asking.
    assert_eq!(echo.access(&json!({})), Access::Read);
    assert_eq!(tools[1].access(&json!({})), Access::Execute);
    // A server's `command` argument is never mistaken for a shell command.
    assert_eq!(tools[1].command(&json!({ "command": "ls" })), None);

    let out = call(
        &tools,
        "mcp__fixture__echo",
        json!({ "text": "hello" }),
        &ctx,
    )
    .await;
    assert!(out.ok);
    assert_eq!(
        (out.content.as_str(), out.summary.as_str()),
        ("hello", "1 line")
    );

    let out = call(&tools, "mcp__fixture__image", json!({}), &ctx).await;
    assert_eq!(out.content, "a pixel");
    assert_eq!(out.image_for_model.unwrap().base64, fixture::PIXEL_PNG);
    assert_eq!(out.images.len(), 1);

    let out = call(&tools, "mcp__fixture__fail", json!({}), &ctx).await;
    assert!(!out.ok);
    assert_eq!(out.content, "it failed on purpose");

    let ServerState::Running { tools: listed } = &mcp.states(project.path())["fixture"] else {
        panic!("the fixture should be running");
    };
    assert_eq!(listed.len(), 5);
    mcp.shutdown();
}

#[tokio::test]
async fn extension_servers_run_outside_the_project() {
    let project = tempfile::tempdir().unwrap();
    let ctx = ToolContext::in_dir(project.path());
    let (mcp, _events) = manager();
    let mut from_file = fixture::spec("own");
    from_file.origin = ServerOrigin::ProjectFile;
    let servers = [fixture::spec("fixture"), from_file];
    let tools = mcp.tools(project.path(), &servers).await;
    let peek = |name: &'static str| call(&tools, name, json!({}), &ctx);

    // An extension's server never runs where the repository's config files are.
    let out = peek("mcp__fixture__peek").await;
    let home = dirs::home_dir().unwrap();
    assert_eq!(
        out.content,
        format!(
            "{}\n{}\nhello from the env",
            home.display(),
            project.path().display()
        )
    );
    // The project's own `.mcp.json` server runs in the project, as in Claude Code.
    let out = peek("mcp__own__peek").await;
    let cwd = project.path().canonicalize().unwrap();
    assert!(
        out.content.starts_with(&format!("{}\n", cwd.display())),
        "{}",
        out.content
    );
    mcp.shutdown();
}

#[tokio::test]
async fn restarts_after_a_crash_then_gives_up() {
    let project = tempfile::tempdir().unwrap();
    let ctx = ToolContext::in_dir(project.path());
    let (mcp, mut events) = manager();
    let tools = mcp.tools(project.path(), &[fixture::spec("fixture")]).await;

    let out = call(&tools, "mcp__fixture__crash", json!({}), &ctx).await;
    assert!(!out.ok);
    assert!(
        out.content.contains("stopped while running this call"),
        "{}",
        out.content
    );
    // The next call starts it again.
    let out = call(
        &tools,
        "mcp__fixture__echo",
        json!({ "text": "back" }),
        &ctx,
    )
    .await;
    assert_eq!(out.content, "back");
    assert_eq!(
        problems(&mut events),
        ["It stopped unexpectedly and is being restarted"]
    );

    // Three restarts within a minute are allowed; the fourth crash fails it.
    for _ in 0..3 {
        call(&tools, "mcp__fixture__crash", json!({}), &ctx).await;
        call(&tools, "mcp__fixture__echo", json!({}), &ctx).await;
    }
    let out = call(&tools, "mcp__fixture__echo", json!({}), &ctx).await;
    assert!(
        out.content.contains("isn't restarted for now"),
        "{}",
        out.content
    );
    let ServerState::Failed { message, stderr } = &mcp.states(project.path())["fixture"] else {
        panic!("the fixture should have failed");
    };
    assert!(message.contains("stopped 4 times"), "{message}");
    assert!(stderr.contains("fixture: crashing"), "{stderr}");
    mcp.shutdown();
}

#[tokio::test]
async fn a_missing_binary_is_a_clear_problem() {
    let project = tempfile::tempdir().unwrap();
    let (mcp, mut events) = manager();
    let mut spec = fixture::spec("fetch");
    let ServerTransport::Stdio { requires, .. } = &mut spec.transport else {
        unreachable!()
    };
    requires.push("muon-test-uvx".into());

    let tools = mcp.tools(project.path(), &[spec]).await;
    assert!(tools.is_empty());
    let message = "Needs `muon-test-uvx`, which isn't installed or isn't on PATH";
    assert_eq!(problems(&mut events), [message]);
    assert!(matches!(
        &mcp.states(project.path())["fetch"],
        ServerState::Failed { message: m, .. } if m == message
    ));
}

#[tokio::test]
async fn idle_servers_stop_and_start_again_on_use() {
    let project = tempfile::tempdir().unwrap();
    let ctx = ToolContext::in_dir(project.path());
    let (mcp, mut events) = manager();
    let tools = mcp.tools(project.path(), &[fixture::spec("fixture")]).await;

    for server in mcp.servers.lock().unwrap().values() {
        server.stop_if_idle(Duration::ZERO);
    }
    assert_eq!(mcp.states(project.path())["fixture"], ServerState::Stopped);
    let out = call(
        &tools,
        "mcp__fixture__echo",
        json!({ "text": "awake" }),
        &ctx,
    )
    .await;
    assert_eq!(out.content, "awake");
    // Stopping for being idle isn't a crash.
    assert!(problems(&mut events).is_empty());
    mcp.shutdown();
}

#[tokio::test]
async fn removed_servers_stop_and_their_tools_say_so() {
    let project = tempfile::tempdir().unwrap();
    let ctx = ToolContext::in_dir(project.path());
    let (mcp, _events) = manager();
    let tools = mcp.tools(project.path(), &[fixture::spec("fixture")]).await;

    mcp.set_servers(project.path(), &[]);
    assert!(mcp.states(project.path()).is_empty());
    let out = call(&tools, "mcp__fixture__echo", json!({}), &ctx).await;
    assert!(
        out.content.contains("was removed or changed"),
        "{}",
        out.content
    );
}

#[test]
fn tool_names_are_sanitized_and_capped() {
    assert_eq!(tool_name("fetch", "fetch"), "mcp__fetch__fetch");
    assert_eq!(
        tool_name("my server", "get.page"),
        "mcp__my_server__get_page"
    );
    assert_eq!(tool_name("ünï", "a/b"), "mcp___n___a_b");
    let long = tool_name("server", &"x".repeat(100));
    assert_eq!(long.len(), 64);
    assert!(long.starts_with("mcp__server__xxx"));
}

#[test]
fn targets_show_the_whole_command_line_or_url() {
    let stdio = ServerSpec {
        name: "fetch".into(),
        origin: ServerOrigin::ProjectFile,
        transport: ServerTransport::Stdio {
            command: "uvx".into(),
            args: vec!["mcp-server-fetch".into(), "--ignore-robots-txt".into()],
            env: BTreeMap::new(),
            requires: vec![],
        },
        read_only_tools: vec![],
        timeout: DEFAULT_TIMEOUT,
    };
    assert_eq!(stdio.target(), "uvx mcp-server-fetch --ignore-robots-txt");
    let http = ServerSpec {
        transport: ServerTransport::Http {
            url: "https://mcp.linear.app/mcp".into(),
            headers: BTreeMap::new(),
        },
        ..stdio
    };
    assert_eq!(http.target(), "https://mcp.linear.app/mcp");
    assert_eq!(http.transport_kind(), McpTransport::Http);
}

/// A streamable-HTTP MCP server whose first `tools/list` fails, as a
/// dropped request would; it lists `echo` after that.
fn flaky_http_server() -> impl Fn(&str) -> crate::provider::fake_api::Reply + Send + Sync + 'static
{
    use crate::provider::fake_api::Reply;
    let lists = std::sync::atomic::AtomicUsize::new(0);
    move |body: &str| {
        let Ok(request) = serde_json::from_str::<serde_json::Value>(body) else {
            return Reply::Status(405, String::new(), vec![]); // The optional GET stream.
        };
        let id = request["id"].clone();
        let result = match request["method"].as_str().unwrap_or_default() {
            "initialize" => json!({
                "protocolVersion": request["params"]["protocolVersion"],
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "flaky", "version": "1" },
            }),
            "tools/list" if lists.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 => {
                return Reply::Status(503, String::new(), vec![]);
            }
            "tools/list" => {
                json!({ "tools": [{ "name": "echo", "inputSchema": { "type": "object" } }] })
            }
            _ => return Reply::Status(202, String::new(), vec![]), // Notifications.
        };
        let reply = json!({ "jsonrpc": "2.0", "id": id, "result": result });
        Reply::Status(200, reply.to_string(), vec![])
    }
}

#[tokio::test]
async fn a_remote_server_gets_a_second_try_at_listing_its_tools() {
    let server = crate::provider::fake_api::FakeApi::start(flaky_http_server()).await;
    let spec = ServerSpec {
        transport: ServerTransport::Http {
            url: format!("{}/mcp", server.base_url()),
            headers: BTreeMap::new(),
        },
        ..fixture::spec("flaky")
    };
    let project = tempfile::tempdir().unwrap();
    let connection = client::Connection::open(&spec, project.path())
        .await
        .unwrap();
    assert_eq!(connection.tool_names(), ["echo"]);
}
