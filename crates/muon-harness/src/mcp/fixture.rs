//! A real stdio MCP server for tests, with no dependency on node or uvx: the
//! test binary runs itself with [`FIXTURE_ENV`] set, and the one test it's
//! told to run serves MCP on stdin and stdout. The test harness's own lines on
//! stdout aren't JSON, and MCP clients skip those.
//!
//! Tools: `echo` (returns `text`), `image` (text and a PNG), `fail` (an error
//! result), `crash` (the process exits mid-call) and `peek` (returns the
//! working directory and `$FIXTURE_GREETING`).

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::json;

use super::{DEFAULT_TIMEOUT, ServerOrigin, ServerSpec, ServerTransport};

/// Set to anything to make the test binary serve MCP.
const FIXTURE_ENV: &str = "MUON_MCP_FIXTURE";

/// A 1×1 transparent PNG.
pub const PIXEL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

/// A spec that runs the fixture, as server `name`.
pub fn spec(name: &str) -> ServerSpec {
    let (command, args, env) = command();
    ServerSpec {
        name: name.into(),
        origin: ServerOrigin::Extension("acme.fixture".into()),
        transport: ServerTransport::Stdio {
            command,
            args,
            env,
            requires: Vec::new(),
        },
        read_only_tools: vec!["echo".into()],
        timeout: DEFAULT_TIMEOUT,
    }
}

/// The command line and environment that run the fixture.
pub fn command() -> (String, Vec<String>, BTreeMap<String, String>) {
    let exe = std::env::current_exe().expect("the test binary's path");
    let args = ["mcp::fixture::serve_when_asked", "--exact", "--quiet"];
    let env = BTreeMap::from([
        (FIXTURE_ENV.to_owned(), "1".to_owned()),
        (
            "FIXTURE_GREETING".to_owned(),
            "hello from the env".to_owned(),
        ),
    ]);
    (
        exe.to_string_lossy().into_owned(),
        args.map(str::to_owned).to_vec(),
        env,
    )
}

/// Serve MCP when this test binary was started as the fixture; a no-op in a
/// normal test run. Each test binary that runs [`command`] has a test at
/// `mcp::fixture::serve_when_asked` that calls it (muon-core has one too).
pub fn serve_if_asked() {
    if std::env::var_os(FIXTURE_ENV).is_none() {
        return;
    }
    log("fixture: starting");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let service = Fixture.serve(rmcp::transport::stdio()).await.unwrap();
        let _ = service.waiting().await;
    });
    std::process::exit(0);
}

#[cfg(test)]
#[test]
fn serve_when_asked() {
    serve_if_asked()
}

/// Straight to stderr: the test harness would capture `eprintln!`.
fn log(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

struct Fixture;

fn tool(name: &'static str, description: &'static str) -> Tool {
    let schema = json!({ "type": "object", "properties": { "text": { "type": "string" } } });
    let serde_json::Value::Object(schema) = schema else {
        unreachable!()
    };
    Tool::new(name, description, Arc::new(schema))
}

impl ServerHandler for Fixture {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult {
            tools: vec![
                tool("echo", "Echo the text back."),
                tool("image", "Return a picture."),
                tool("fail", "Always fails."),
                tool("crash", "Exit in the middle of the call."),
                tool("peek", "Show the working directory, project and greeting."),
            ],
            ..Default::default()
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let text = request
            .arguments
            .as_ref()
            .and_then(|args| args.get("text"))
            .and_then(|text| text.as_str())
            .unwrap_or_default()
            .to_owned();
        let result = match request.name.as_ref() {
            "echo" => CallToolResult::success(vec![ContentBlock::text(text)]),
            "image" => CallToolResult::success(vec![
                ContentBlock::text("a pixel"),
                ContentBlock::image(PIXEL_PNG, "image/png"),
            ]),
            "fail" => CallToolResult::error(vec![ContentBlock::text("it failed on purpose")]),
            "crash" => {
                log("fixture: crashing");
                std::process::exit(3)
            }
            "peek" => {
                let cwd = std::env::current_dir().unwrap();
                let greeting = std::env::var("FIXTURE_GREETING").unwrap_or_default();
                let project = std::env::var("MUON_PROJECT_DIR").unwrap_or_default();
                CallToolResult::success(vec![ContentBlock::text(format!(
                    "{}\n{project}\n{greeting}",
                    cwd.display()
                ))])
            }
            other => return Err(ErrorData::invalid_params(format!("no tool {other}"), None)),
        };
        Ok(result.into())
    }
}
