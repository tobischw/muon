//! One live connection to an MCP server: its process (for stdio), the MCP
//! session, the tools it lists, and the end of what it printed to stderr.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::header::{HeaderName, HeaderValue};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, Implementation,
    JsonObject, Tool,
};
use rmcp::service::{NotificationContext, RunningService};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{StreamableHttpClientTransport, TokioChildProcess};
use rmcp::{ClientHandler, RoleClient, ServiceError, ServiceExt};
use tokio::io::{AsyncRead, AsyncReadExt};

use super::{ServerOrigin, ServerSpec, ServerTransport};

/// How long a server may take to start and answer `initialize`. Generous,
/// because `uvx` and `npx` download the server on first use.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
/// The pause before listing a remote server's tools a second time.
const LIST_RETRY_DELAY: Duration = Duration::from_millis(500);
/// The project a stdio server serves, as an absolute path.
const PROJECT_DIR_ENV: &str = "MUON_PROJECT_DIR";
/// How much of a server's stderr is kept, to show why it failed.
const STDERR_TAIL_BYTES: usize = 2048;

/// Why a server couldn't start, with what it printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Failure {
    pub message: String,
    pub stderr: String,
}

impl Failure {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            stderr: String::new(),
        }
    }
}

pub(super) struct Connection {
    service: RunningService<RoleClient, Handler>,
    tools: Mutex<Vec<Tool>>,
    /// Set when the server announces that its tool list changed.
    tools_changed: Arc<AtomicBool>,
    stderr: StderrTail,
    group: ProcessGroup,
    /// Reached over HTTP, where a request can fail for the network's sake.
    remote: bool,
}

impl Connection {
    /// Start the server and list its tools.
    pub async fn open(spec: &ServerSpec, project: &Path) -> Result<Self, Failure> {
        let tools_changed = Arc::new(AtomicBool::new(false));
        let handler = Handler {
            tools_changed: tools_changed.clone(),
        };
        let stderr = StderrTail::default();
        let (service, group) = match &spec.transport {
            ServerTransport::Stdio {
                command,
                args,
                env,
                requires,
            } => {
                let cwd = working_dir(&spec.origin, project);
                check_requires(command, requires, &cwd)?;
                let mut cmd = tokio::process::Command::new(command);
                // Provider keys only if its definition names them in `env`.
                crate::child_env::scrub(cmd.as_std_mut());
                // Its own process group, so helpers it starts (`npx` → `node`) stop with it.
                cmd.args(args)
                    .env(PROJECT_DIR_ENV, project)
                    .envs(env)
                    .current_dir(&cwd)
                    .process_group(0);
                let (transport, pipe) = TokioChildProcess::builder(cmd)
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|e| Failure::new(format!("Couldn't start {command}: {e}")))?;
                let group = ProcessGroup::new(transport.id());
                if let Some(pipe) = pipe {
                    stderr.capture(pipe);
                }
                let service = initialize(handler.serve(transport), &stderr).await?;
                (service, group)
            }
            ServerTransport::Http { url, headers } => {
                let config = StreamableHttpClientTransportConfig::with_uri(url.as_str())
                    .custom_headers(header_map(headers)?);
                let transport = StreamableHttpClientTransport::from_config(config);
                let service = initialize(handler.serve(transport), &stderr).await?;
                (service, ProcessGroup::new(None))
            }
        };
        let remote = matches!(spec.transport, ServerTransport::Http { .. });
        let listed = tokio::time::timeout(STARTUP_TIMEOUT, list_tools(&service, remote)).await;
        let tools = match listed {
            Ok(Ok(tools)) => tools,
            Ok(Err(e)) => return Err(failure(&stderr, format!("Couldn't list its tools: {e}"))),
            Err(_) => return Err(failure(&stderr, "It didn't list its tools in time".into())),
        };
        Ok(Self {
            service,
            tools: Mutex::new(tools),
            tools_changed,
            stderr,
            group,
            remote,
        })
    }

    /// The process exited or the session ended.
    pub fn is_closed(&self) -> bool {
        self.service.is_transport_closed()
    }

    /// The tools it offers, listed again if it said the list changed.
    pub async fn tools(&self) -> Result<Vec<Tool>, String> {
        if self.tools_changed.swap(false, Ordering::Relaxed) {
            let tools = list_tools(&self.service, self.remote)
                .await
                .map_err(|e| format!("Couldn't list its tools: {e}"))?;
            *self.tools.lock().expect("tools lock") = tools;
        }
        Ok(self.tools.lock().expect("tools lock").clone())
    }

    pub fn tool_names(&self) -> Vec<String> {
        let tools = self.tools.lock().expect("tools lock");
        tools.iter().map(|t| t.name.to_string()).collect()
    }

    pub async fn call(
        &self,
        tool: &str,
        arguments: Option<JsonObject>,
    ) -> Result<CallToolResult, ServiceError> {
        let mut params = CallToolRequestParams::new(tool.to_owned());
        params.arguments = arguments;
        self.service.call_tool(params).await
    }

    pub fn stderr(&self) -> String {
        self.stderr.text()
    }

    /// Stop the server now, without waiting for the session to wind down.
    pub fn kill(&self) {
        self.group.terminate();
    }
}

/// The server's tools. Listing changes nothing, so a remote server gets a
/// second try; tool calls never do, since they may have side effects.
async fn list_tools(
    service: &RunningService<RoleClient, Handler>,
    remote: bool,
) -> Result<Vec<Tool>, ServiceError> {
    match service.list_all_tools().await {
        Err(e) if remote && !service.is_transport_closed() => {
            tracing::debug!("listing an MCP server's tools failed, trying again: {e}");
            tokio::time::sleep(LIST_RETRY_DELAY).await;
            service.list_all_tools().await
        }
        listed => listed,
    }
}

async fn initialize<E: std::fmt::Display>(
    serving: impl Future<Output = Result<RunningService<RoleClient, Handler>, E>>,
    stderr: &StderrTail,
) -> Result<RunningService<RoleClient, Handler>, Failure> {
    match tokio::time::timeout(STARTUP_TIMEOUT, serving).await {
        Ok(Ok(service)) => Ok(service),
        Ok(Err(e)) => Err(failure(stderr, format!("It didn't start: {e}"))),
        Err(_) => Err(failure(
            stderr,
            format!("It didn't start within {}s", STARTUP_TIMEOUT.as_secs()),
        )),
    }
}

/// A startup failure, with what the server printed so far.
fn failure(stderr: &StderrTail, message: String) -> Failure {
    Failure {
        message,
        stderr: stderr.text(),
    }
}

/// Where a stdio server runs. An extension's server (`user.mcp`'s too) runs
/// from the user's home folder, never from the project: `npx`, `uvx` and
/// the like read config files (`.npmrc`, `uv.toml`) from their working
/// folder, so a repository could otherwise point them at its own registry or
/// index. Home is the user's own, and it's where the same command typed in a
/// terminal would usually start; the project still reaches the server as
/// [`PROJECT_DIR_ENV`]. A project's own `.mcp.json` server runs in the
/// project, as in Claude Code: the user approved it for that repository.
fn working_dir(origin: &ServerOrigin, project: &Path) -> PathBuf {
    match origin {
        ServerOrigin::ProjectFile => project.to_path_buf(),
        ServerOrigin::Extension(_) => dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")),
    }
}

/// Fails with "needs `uvx`" when the command or a required binary is missing,
/// which is clearer than the spawn error.
fn check_requires(command: &str, requires: &[String], cwd: &Path) -> Result<(), Failure> {
    let missing: Vec<&str> = std::iter::once(command)
        .chain(requires.iter().map(String::as_str))
        .filter(|binary| find_binary(binary, cwd).is_none())
        .collect();
    match missing.as_slice() {
        [] => Ok(()),
        [one] => Err(Failure::new(format!(
            "Needs `{one}`, which isn't installed or isn't on PATH"
        ))),
        several => Err(Failure::new(format!(
            "Needs {}, which aren't installed or aren't on PATH",
            several
                .iter()
                .map(|b| format!("`{b}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// Where `binary` is: a path (relative to the server's working folder), or
/// found on PATH.
fn find_binary(binary: &str, cwd: &Path) -> Option<PathBuf> {
    if binary.contains('/') {
        let path = cwd.join(binary);
        return path.is_file().then_some(path);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(binary))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn header_map(
    headers: &std::collections::BTreeMap<String, String>,
) -> Result<HashMap<HeaderName, HeaderValue>, Failure> {
    headers
        .iter()
        .map(|(name, value)| {
            let parsed = HeaderName::try_from(name.as_str())
                .ok()
                .zip(HeaderValue::try_from(value.as_str()).ok());
            parsed.ok_or_else(|| Failure::new(format!("The header {name} isn't valid")))
        })
        .collect()
}

/// Muon's side of the session: who it is, and noticing tool list changes.
struct Handler {
    tools_changed: Arc<AtomicBool>,
}

impl ClientHandler for Handler {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::new(
            ClientCapabilities::default(),
            Implementation::new("muon", env!("CARGO_PKG_VERSION")),
        )
    }

    async fn on_tool_list_changed(&self, _context: NotificationContext<RoleClient>) {
        self.tools_changed.store(true, Ordering::Relaxed);
    }
}

/// The last [`STDERR_TAIL_BYTES`] a server printed to stderr. Reading also
/// keeps the pipe drained, so a chatty server never blocks on it.
#[derive(Clone, Default)]
struct StderrTail(Arc<Mutex<VecDeque<u8>>>);

impl StderrTail {
    fn capture(&self, mut pipe: impl AsyncRead + Unpin + Send + 'static) {
        let tail = self.0.clone();
        tokio::spawn(async move {
            let mut chunk = [0u8; 4096];
            while let Ok(n @ 1..) = pipe.read(&mut chunk).await {
                let mut tail = tail.lock().expect("stderr lock");
                tail.extend(&chunk[..n]);
                let excess = tail.len().saturating_sub(STDERR_TAIL_BYTES);
                tail.drain(..excess);
            }
        });
    }

    fn text(&self) -> String {
        let tail = self.0.lock().expect("stderr lock");
        String::from_utf8_lossy(&tail.iter().copied().collect::<Vec<_>>())
            .trim()
            .to_owned()
    }
}

/// A stdio server's process group. Signalled when the connection is dropped,
/// on top of rmcp's own cleanup, which only stops the direct child and only
/// once the runtime gets to it (not on quit).
struct ProcessGroup(AtomicI32);

impl ProcessGroup {
    fn new(pid: Option<u32>) -> Self {
        Self(AtomicI32::new(
            pid.and_then(|p| i32::try_from(p).ok()).unwrap_or(0),
        ))
    }

    fn terminate(&self) {
        let group = self.0.swap(0, Ordering::Relaxed);
        // Never 0 or 1: killpg(0) would signal Muon's own group.
        if group > 1 {
            // SAFETY: killpg only sends a signal; it has no memory-safety preconditions.
            unsafe { libc::killpg(group, libc::SIGTERM) };
        }
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        self.terminate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_binaries_are_named() {
        let dir = tempfile::tempdir().unwrap();
        assert!(check_requires("sh", &[], dir.path()).is_ok());
        let one = check_requires("sh", &["muon-no-such-binary".into()], dir.path()).unwrap_err();
        assert_eq!(
            one.message,
            "Needs `muon-no-such-binary`, which isn't installed or isn't on PATH"
        );
        let two = check_requires("./run.sh", &["muon-nope".into()], dir.path()).unwrap_err();
        assert!(
            two.message.contains("`./run.sh`, `muon-nope`"),
            "{}",
            two.message
        );
        std::fs::write(dir.path().join("run.sh"), "").unwrap();
        assert!(check_requires("./run.sh", &[], dir.path()).is_ok());
    }

    #[test]
    fn invalid_headers_are_a_failure() {
        let mut headers = std::collections::BTreeMap::new();
        headers.insert("Authorization".to_owned(), "Bearer x".to_owned());
        assert_eq!(header_map(&headers).unwrap().len(), 1);
        headers.insert("Bad Name".to_owned(), "x".to_owned());
        assert!(header_map(&headers).is_err());
    }
}
