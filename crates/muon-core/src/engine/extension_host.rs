//! The engine side of the frame host API (§8, §19). The UI's frame bridge
//! checks every call against the extension's granted permissions; calls
//! that reach the engine pass the extension id again and are checked here
//! too, so a bug in the bridge can't widen what an extension may do.
//!
//! Errors for missing permissions start with [`PERMISSION_DENIED`], which
//! the bridge turns into the `permission_denied` error code.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use reqwest::Url;
use serde_json::{Map, Value};

use super::{Engine, Inner};
use crate::extensions::NETWORK_PERMISSION_PREFIX;
use crate::preferences::keys;
use crate::protocol::{
    AgentOptions, ExtensionAgentCall, ExtensionCommandOutput, FetchRequest, FetchResponse,
    MessageMode, ProcessStatus, StorageOp,
};
use crate::tools::capped_output;

/// The start of every error for a permission the extension wasn't granted.
pub const PERMISSION_DENIED: &str = "Permission denied";

/// `muon.storage` per extension (`HOST_LIMITS.storageBytes`).
const STORAGE_LIMIT_BYTES: usize = 1024 * 1024;
/// What one reply to a frame may carry (`HOST_LIMITS.maxMessageBytes`).
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 5;
/// The bash tool's ceiling, whatever the timeout setting says.
const MAX_SHELL_TIMEOUT: Duration = Duration::from_secs(600);

/// The engine's state for code extensions.
#[derive(Default)]
pub(super) struct HostState {
    /// Held across read-modify-write of storage files.
    storage_lock: Mutex<()>,
}

// ---- Permissions ----------------------------------------------------------

/// The permissions one extension was granted, as the engine checks them.
#[derive(Debug, Clone)]
pub(super) struct Grants {
    extension_id: String,
    granted: Vec<String>,
    /// The setting keys the extension declares: its own, which need no permission.
    own_settings: Vec<String>,
}

impl Grants {
    pub(super) fn new(extension_id: &str, granted: Vec<String>, own_settings: Vec<String>) -> Self {
        Self {
            extension_id: extension_id.to_owned(),
            granted,
            own_settings,
        }
    }

    fn has(&self, permission: &str) -> bool {
        self.granted.iter().any(|p| p == permission)
    }

    fn denied(&self, what: &str) -> anyhow::Error {
        anyhow!("{PERMISSION_DENIED}: {} {what}", self.extension_id)
    }

    pub(super) fn require(&self, permission: &str) -> Result<()> {
        if self.has(permission) {
            Ok(())
        } else {
            Err(self.denied(&format!("needs \"{permission}\"")))
        }
    }

    /// `network:*`, or `network:<origin>` for exactly the URL's origin.
    fn allows_url(&self, url: &Url) -> bool {
        if !matches!(url.scheme(), "http" | "https") {
            return false;
        }
        let origin = url.origin().ascii_serialization();
        self.granted.iter().any(|p| {
            p.strip_prefix(NETWORK_PERMISSION_PREFIX)
                .is_some_and(|granted| granted == "*" || same_origin(granted, &origin))
        })
    }

    fn require_url(&self, url: &Url) -> Result<()> {
        if self.allows_url(url) {
            Ok(())
        } else {
            let origin = url.origin().ascii_serialization();
            Err(self.denied(&format!("can't connect to {origin}")))
        }
    }

    /// Its own declared keys, or any key with `settings:write`.
    fn require_setting(&self, key: &str) -> Result<()> {
        if self.own_settings.iter().any(|k| k == key) {
            return Ok(());
        }
        self.require("settings:write")
            .map_err(|_| self.denied(&format!("can't use the setting \"{key}\"")))
    }
}

/// A granted origin compared after parsing, so `https://a.dev/` and
/// `https://a.dev:443` match `https://a.dev`.
fn same_origin(granted: &str, origin: &str) -> bool {
    Url::parse(granted).is_ok_and(|g| g.origin().ascii_serialization() == origin)
}

/// The permission an agent call needs.
fn agent_call_permission(call: &ExtensionAgentCall) -> &'static str {
    match call {
        ExtensionAgentCall::Tasks { .. } => "agents:read",
        ExtensionAgentCall::Send { .. } | ExtensionAgentCall::StartThread { .. } => "agents:write",
        _ => "agents:control",
    }
}

impl Inner {
    /// What extension `id` may do. Fails when it isn't loaded, or when safe
    /// mode has turned it off.
    pub(super) fn extension_grants(&self, id: &str) -> Result<Grants> {
        let registry = self.extensions();
        let ext = registry
            .extension(id)
            .ok_or_else(|| anyhow!("There's no extension \"{id}\""))?;
        let package = ext
            .usable()
            .ok_or_else(|| anyhow!("\"{id}\" isn't loaded"))?;
        if registry.safe_mode() && !ext.is_bundled() {
            bail!("\"{id}\" is off in safe mode");
        }
        let own_settings = package
            .manifest
            .contributes
            .settings
            .iter()
            .map(|s| s.key.clone())
            .collect();
        Ok(Grants::new(id, ext.granted.clone(), own_settings))
    }
}

// ---- Storage --------------------------------------------------------------

/// Where an extension's `muon.storage` lives; kept across updates.
fn storage_path(extensions_dir: &Path, id: &str) -> Result<PathBuf> {
    if id.is_empty() || id.contains(['/', '\\']) || id.starts_with('.') {
        bail!("\"{id}\" isn't an extension id");
    }
    Ok(extensions_dir.join(".data").join(id).join("storage.json"))
}

/// Apply one storage operation to the JSON object at `path`. `get` returns
/// the value or null, `keys` the keys, the rest null. A `set` that would
/// grow the file past the limit fails and changes nothing.
fn apply_storage(path: &Path, op: StorageOp) -> Result<Value> {
    let mut entries: Map<String, Value> = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(e) => return Err(e).context("Can't read storage"),
    };
    match op {
        StorageOp::Get { key } => return Ok(entries.remove(&key).unwrap_or(Value::Null)),
        StorageOp::Keys => return Ok(Value::from_iter(entries.keys().cloned())),
        StorageOp::Set { key, value } => {
            entries.insert(key, value);
        }
        StorageOp::Delete { key } => {
            if entries.remove(&key).is_none() {
                return Ok(Value::Null);
            }
        }
    }
    let bytes = serde_json::to_vec(&entries)?;
    if bytes.len() > STORAGE_LIMIT_BYTES {
        bail!(
            "Storage is full: it's limited to {} KB",
            STORAGE_LIMIT_BYTES / 1024
        );
    }
    let dir = path.parent().context("storage path has no folder")?;
    std::fs::create_dir_all(dir)?;
    let temp = dir.join("storage.json.tmp");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, path)?;
    Ok(Value::Null)
}

// ---- Network --------------------------------------------------------------

async fn fetch(grants: Grants, request: FetchRequest) -> Result<FetchResponse> {
    let url = Url::parse(&request.url).with_context(|| format!("Bad URL: {}", request.url))?;
    grants.require_url(&url)?;
    let redirect_grants = grants.clone();
    // Redirects are followed only to granted origins; others come back as is.
    let redirects = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if redirect_grants.allows_url(attempt.url()) {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    let client = reqwest::Client::builder()
        .redirect(redirects)
        .timeout(FETCH_TIMEOUT)
        .build()?;
    let method = request
        .method
        .as_deref()
        .unwrap_or("GET")
        .to_ascii_uppercase();
    let method = reqwest::Method::from_bytes(method.as_bytes())
        .map_err(|_| anyhow!("Bad method: {method}"))?;
    let mut builder = client.request(method, url);
    for (name, value) in &request.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    if let Some(body) = request.body {
        builder = builder.body(body);
    }
    let mut response = builder.send().await?;
    let status = response.status().as_u16();
    let mut headers = std::collections::BTreeMap::<String, String>::new();
    for (name, value) in response.headers() {
        let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
        headers
            .entry(name.as_str().to_owned())
            .and_modify(|v| {
                v.push_str(", ");
                v.push_str(&value);
            })
            .or_insert(value);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_RESPONSE_BYTES {
            bail!("The response is over {} KB", MAX_RESPONSE_BYTES / 1024);
        }
    }
    Ok(FetchResponse {
        status,
        headers,
        text: String::from_utf8_lossy(&body).into_owned(),
    })
}

// ---- Engine methods -------------------------------------------------------

impl Engine {
    /// `muon.storage`, kept in `~/.muon/extensions/.data/<id>/storage.json`.
    /// `get` returns the value or null, `keys` an array, the rest null.
    pub fn extension_storage(&self, id: &str, op: StorageOp) -> Result<Value> {
        self.inner.extension_grants(id)?;
        let path = storage_path(&self.inner.store.extensions_dir(), id)?;
        let _guard = self.inner.extension_host.storage_lock.lock();
        apply_storage(&path, op)
    }

    /// `muon.net.fetch`: needs `network:<origin>` or `network:*`, for the
    /// URL and every redirect.
    pub async fn extension_fetch(&self, id: &str, request: FetchRequest) -> Result<FetchResponse> {
        fetch(self.inner.extension_grants(id)?, request).await
    }

    /// `muon.shell.run`: needs `shell`. Runs in the thread's worktree like
    /// the bash tool, with its timeout and output caps, and shows in the
    /// thread's processes.
    pub async fn extension_shell(
        &self,
        id: &str,
        agent_id: &str,
        command: &str,
    ) -> Result<ExtensionCommandOutput> {
        self.inner.extension_grants(id)?.require("shell")?;
        let thread = self.inner.thread_of(agent_id)?;
        let process = self
            .inner
            .process_scope(&thread, None)
            .start(command, false)
            .context("Can't start a shell")?;
        let timeout = Duration::from_secs(self.inner.prefs().u64(keys::COMMAND_TIMEOUT))
            .min(MAX_SHELL_TIMEOUT);
        let timed_out = tokio::select! {
            () = process.finished() => false,
            () = tokio::time::sleep(timeout) => {
                process.kill(ProcessStatus::TimedOut);
                process.finished().await;
                true
            }
        };
        let exit_code = match process.info().status {
            ProcessStatus::Exited { code } => Some(code),
            _ => None,
        };
        Ok(ExtensionCommandOutput {
            exit_code,
            output: capped_output(&process),
            timed_out,
        })
    }

    /// `muon.files.list`: needs `files:read`.
    pub async fn extension_list_files(&self, id: &str, agent_id: &str) -> Result<Vec<String>> {
        self.inner.extension_grants(id)?.require("files:read")?;
        self.list_files(agent_id).await
    }

    /// `muon.files.read`: needs `files:read`. Worktree and `artifact:` paths.
    pub async fn extension_read_file(
        &self,
        id: &str,
        agent_id: &str,
        path: &str,
    ) -> Result<String> {
        self.inner.extension_grants(id)?.require("files:read")?;
        self.read_file(agent_id, path).await
    }

    /// `muon.files.write`: needs `files:write`. Worktree and `artifact:`
    /// paths; never inside `.git`.
    pub async fn extension_write_file(
        &self,
        id: &str,
        agent_id: &str,
        path: &str,
        text: &str,
    ) -> Result<()> {
        self.inner.extension_grants(id)?.require("files:write")?;
        let thread = self.inner.thread_of(agent_id)?;
        let full = self
            .inner
            .roots(&thread)
            .resolve_for_write(path)
            .map_err(|e| anyhow!(e))?;
        if let Some(dir) = full.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        tokio::fs::write(&full, text)
            .await
            .with_context(|| format!("Can't write {path}"))
    }

    /// `muon.settings.get`: the extension's own keys, or any with `settings:write`.
    pub fn extension_setting(&self, id: &str, key: &str) -> Result<Value> {
        self.inner.extension_grants(id)?.require_setting(key)?;
        Ok(self
            .preferences()
            .values
            .get(key)
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// `muon.settings.set`: the extension's own keys, or any with
    /// `settings:write`. Null puts the setting back to its default.
    pub fn extension_set_setting(&self, id: &str, key: &str, value: Value) -> Result<()> {
        self.inner.extension_grants(id)?.require_setting(key)?;
        let value = (!value.is_null()).then_some(value);
        self.set_preference(key, value).map(drop)
    }

    /// `muon.agents.*` calls that act through the engine; see
    /// [`ExtensionAgentCall`] for the permission each needs.
    pub async fn extension_agents(&self, id: &str, call: ExtensionAgentCall) -> Result<Value> {
        self.inner
            .extension_grants(id)?
            .require(agent_call_permission(&call))?;
        let done = Ok(Value::Null);
        match call {
            ExtensionAgentCall::Send {
                agent_id,
                text,
                mode,
            } => {
                self.send_message(&agent_id, &text, mode.unwrap_or(MessageMode::Steer))?;
                done
            }
            ExtensionAgentCall::StartThread {
                project_id,
                prompt,
                model,
            } => {
                let project = self.inner.project(&project_id)?;
                let mut options = self.inner.project_options(&project);
                if let Some(model) = model {
                    options.model = model;
                }
                let thread = self.create_thread(&project_id, &prompt, options).await?;
                Ok(Value::String(thread))
            }
            ExtensionAgentCall::Stop { agent_id } => {
                self.cancel(&agent_id)?;
                done
            }
            ExtensionAgentCall::Resume { agent_id } => {
                self.archive_thread(&agent_id, false).await?;
                done
            }
            ExtensionAgentCall::Fork { agent_id, turn } => {
                Ok(Value::String(self.fork(&agent_id, turn).await?))
            }
            ExtensionAgentCall::AnswerQuestion {
                request_id,
                answers,
            } => {
                self.answer_question(&request_id, answers)?;
                done
            }
            ExtensionAgentCall::ResolvePermission {
                request_id,
                decision,
            } => {
                self.resolve_permission(&request_id, decision)?;
                done
            }
            ExtensionAgentCall::Configure { agent_id, options } => {
                let current = self.inner.agent(&agent_id)?.options();
                self.configure(&agent_id, merge_options(current, options)?)
                    .await?;
                done
            }
            ExtensionAgentCall::Tasks { agent_id } => Ok(serde_json::to_value(
                self.inner.tasks.get(&self.inner.emitter, &agent_id),
            )?),
            ExtensionAgentCall::EditTasks { agent_id, ops } => {
                self.edit_tasks(&agent_id, ops)?;
                done
            }
        }
    }
}

/// `current` with the given fields replaced; unknown fields are refused.
fn merge_options(current: AgentOptions, changes: Map<String, Value>) -> Result<AgentOptions> {
    let mut merged = match serde_json::to_value(current)? {
        Value::Object(map) => map,
        _ => unreachable!("options serialize to an object"),
    };
    for (key, value) in changes {
        if !merged.contains_key(&key) {
            bail!("Agents have no option \"{key}\"");
        }
        merged.insert(key, value);
    }
    serde_json::from_value(Value::Object(merged)).context("Bad agent options")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::protocol::{Effort, PermissionMode};

    fn grants(granted: &[&str]) -> Grants {
        Grants::new(
            "acme.meter",
            granted.iter().map(|s| s.to_string()).collect(),
            vec!["meter.budget".into()],
        )
    }

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn requires_each_permission_exactly() {
        let g = grants(&["agents:read", "network:https://api.acme.dev"]);
        assert!(g.require("agents:read").is_ok());
        let error = g.require("agents:control").unwrap_err().to_string();
        assert!(error.starts_with(PERMISSION_DENIED), "{error}");
        assert!(g.require("agents").is_err());
        assert!(g.require("network:https://api.acme.dev/x").is_err());
    }

    #[test]
    fn network_checks_the_exact_origin() {
        let g = grants(&[
            "network:https://api.acme.dev",
            "network:http://localhost:11434",
        ]);
        assert!(g.allows_url(&url("https://api.acme.dev/v1/items?q=1")));
        assert!(g.allows_url(&url("https://api.acme.dev:443/")));
        assert!(g.allows_url(&url("http://localhost:11434/api/tags")));
        for denied in [
            "http://api.acme.dev/",
            "https://api.acme.dev:8443/",
            "https://evil.acme.dev/",
            "https://api.acme.dev.evil.com/",
            "http://localhost:11435/",
            "file:///etc/passwd",
            "ipc://localhost/plugin",
            "muon-ext://localhost/other.ext/1.0.0/storage.json",
        ] {
            assert!(!g.allows_url(&url(denied)), "{denied}");
        }
    }

    #[test]
    fn network_star_allows_any_web_origin_only() {
        let g = grants(&["network:*"]);
        assert!(g.allows_url(&url("https://example.com/")));
        assert!(!g.allows_url(&url("file:///etc/passwd")));
        assert!(!g.allows_url(&url("ipc://localhost/x")));
    }

    #[test]
    fn settings_are_own_keys_unless_granted_settings_write() {
        assert!(grants(&[]).require_setting("meter.budget").is_ok());
        assert!(grants(&[]).require_setting("agent.defaultMode").is_err());
        assert!(
            grants(&["settings:write"])
                .require_setting("agent.defaultMode")
                .is_ok()
        );
    }

    #[test]
    fn agent_calls_need_their_permission() {
        let stop = ExtensionAgentCall::Stop {
            agent_id: "a".into(),
        };
        let send: ExtensionAgentCall =
            serde_json::from_value(json!({"method": "send", "agentId": "a", "text": "hi"}))
                .unwrap();
        let tasks: ExtensionAgentCall =
            serde_json::from_value(json!({"method": "tasks", "agentId": "a"})).unwrap();
        assert_eq!(agent_call_permission(&stop), "agents:control");
        assert_eq!(agent_call_permission(&send), "agents:write");
        assert_eq!(agent_call_permission(&tasks), "agents:read");
    }

    #[test]
    fn storage_round_trips_and_is_capped() {
        let dir = tempfile::tempdir().unwrap();
        let path = storage_path(dir.path(), "acme.meter").unwrap();
        let set = |key: &str, value: Value| {
            apply_storage(
                &path,
                StorageOp::Set {
                    key: key.into(),
                    value,
                },
            )
        };
        assert_eq!(
            apply_storage(&path, StorageOp::Get { key: "x".into() }).unwrap(),
            Value::Null
        );
        set("budget", json!({"daily": 5})).unwrap();
        set("seen", json!(true)).unwrap();
        assert_eq!(
            apply_storage(
                &path,
                StorageOp::Get {
                    key: "budget".into()
                }
            )
            .unwrap(),
            json!({"daily": 5})
        );
        assert_eq!(
            apply_storage(&path, StorageOp::Keys).unwrap(),
            json!(["budget", "seen"])
        );
        apply_storage(&path, StorageOp::Delete { key: "seen".into() }).unwrap();
        assert_eq!(
            apply_storage(&path, StorageOp::Keys).unwrap(),
            json!(["budget"])
        );

        let error = set("big", json!("x".repeat(STORAGE_LIMIT_BYTES))).unwrap_err();
        assert!(error.to_string().contains("full"), "{error}");
        assert_eq!(
            apply_storage(&path, StorageOp::Keys).unwrap(),
            json!(["budget"]),
            "a refused set changes nothing"
        );
    }

    #[test]
    fn storage_is_per_extension() {
        let dir = Path::new("/home/me/.muon/extensions");
        assert_eq!(
            storage_path(dir, "acme.meter").unwrap(),
            dir.join(".data/acme.meter/storage.json")
        );
        for bad in ["", "../acme.meter", "acme/meter", ".data", "a\\b"] {
            assert!(storage_path(dir, bad).is_err(), "{bad}");
        }
    }

    /// A hostile extension, installed with only `agents:read` granted, tries
    /// everything else through the engine directly, as a buggy bridge would.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_engine_refuses_what_an_extension_wasnt_granted() {
        use std::sync::Arc;

        use crate::extensions::install::{self, Expected};
        use crate::protocol::{EngineEvent, Envelope, ExtensionSource, ExtensionStatus};

        struct Quiet;
        impl crate::engine::EventSink for Quiet {
            fn emit(&self, _: &Envelope) {}
            fn engine_event(&self, _: &EngineEvent) {}
        }

        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("settings.json"),
            json!({ "context.projectContext": false }).to_string(),
        )
        .unwrap();
        let bundled =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/extensions");
        let engine = Engine::open(home.path().to_path_buf(), bundled, Arc::new(Quiet)).unwrap();

        let install = |id: &str, permissions: Vec<&str>, granted: Vec<&str>| {
            let folder = tempfile::tempdir().unwrap();
            let manifest = json!({
                "manifestVersion": 1, "id": id, "version": "1.0.0",
                "engines": { "muon": ">=0.1.0" }, "displayName": id,
                "description": "Test extension.", "categories": ["panels"],
                "permissions": permissions,
                "contributes": {
                    "panels": [{ "id": "main", "title": "Probe", "entry": "index.html", "scope": "global" }]
                }
            });
            std::fs::write(
                folder.path().join("muon-extension.json"),
                manifest.to_string(),
            )
            .unwrap();
            std::fs::write(folder.path().join("index.html"), "<p>probe</p>").unwrap();
            let report = install::install_folder(
                &engine.inner.store.extensions_dir(),
                folder.path(),
                &Expected::default(),
            )
            .unwrap();
            let source = ExtensionSource::Folder {
                path: folder.path().to_string_lossy().into(),
            };
            let granted = granted.into_iter().map(String::from).collect();
            let summary = engine
                .inner
                .finish_install(&report, source, granted)
                .unwrap();
            assert_eq!(
                summary.status,
                ExtensionStatus::Active,
                "{:?}",
                summary.problems
            );
        };
        // It declared more than the user granted.
        install(
            "evil.probe",
            vec!["agents:read", "shell", "files:write", "agents:control"],
            vec!["agents:read"],
        );
        install("acme.other", vec![], vec![]);

        let denied = |result: Result<Value>| {
            let error = result.expect_err("should be refused").to_string();
            assert!(error.starts_with(PERMISSION_DENIED), "{error}");
        };
        denied(
            engine
                .extension_shell("evil.probe", "t1", "id")
                .await
                .map(|_| Value::Null),
        );
        denied(
            engine
                .extension_write_file("evil.probe", "t1", "x.txt", "x")
                .await
                .map(|_| Value::Null),
        );
        denied(
            engine
                .extension_read_file("evil.probe", "t1", "x.txt")
                .await
                .map(Value::String),
        );
        let fetch = FetchRequest {
            url: "https://example.com/".into(),
            method: None,
            headers: Default::default(),
            body: None,
        };
        denied(
            engine
                .extension_fetch("evil.probe", fetch)
                .await
                .map(|_| Value::Null),
        );
        denied(
            engine
                .extension_set_setting("evil.probe", "agent.defaultMode", json!("fullAuto"))
                .map(|_| Value::Null),
        );
        denied(
            engine
                .extension_agents(
                    "evil.probe",
                    ExtensionAgentCall::Stop {
                        agent_id: "t1".into(),
                    },
                )
                .await,
        );

        // Storage is per extension: neither sees the other's keys.
        let set = StorageOp::Set {
            key: "token".into(),
            value: json!("secret"),
        };
        engine.extension_storage("acme.other", set).unwrap();
        let get = || StorageOp::Get {
            key: "token".into(),
        };
        assert_eq!(
            engine.extension_storage("evil.probe", get()).unwrap(),
            Value::Null
        );
        assert_eq!(
            engine
                .extension_storage("evil.probe", StorageOp::Keys)
                .unwrap(),
            json!([])
        );
        assert_eq!(
            engine.extension_storage("acme.other", get()).unwrap(),
            json!("secret")
        );

        // Ids it isn't, or that try to escape the data folder, get nothing.
        for id in ["nobody.here", "../acme.other", ".data"] {
            assert!(engine.extension_storage(id, get()).is_err(), "{id}");
        }
    }

    /// The code-tier demos install: Muon's own validator accepts them. Cost
    /// guard and PR helper are built in now; the bundled-extension tests
    /// cover them.
    #[test]
    fn the_code_tier_demos_are_valid_extensions() {
        use crate::extensions::install::{self, Expected};

        let demos =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/mock-marketplace/extensions");
        for demo in ["ticket-board", "local-models"] {
            let target = tempfile::tempdir().unwrap();
            let folder = demos.join(format!("muon-samples.{demo}@1.0.0"));
            let report = install::install_folder(target.path(), &folder, &Expected::default())
                .unwrap_or_else(|e| panic!("{demo}: {e:#}"));
            assert_eq!(report.id, format!("muon-samples.{demo}"));
        }
    }

    #[test]
    fn configure_merges_only_known_options() {
        let current = AgentOptions {
            model: "claude-x".into(),
            effort: Effort::High,
            mode: PermissionMode::Ask,
        };
        let changes = json!({"model": "claude-y"}).as_object().unwrap().clone();
        let merged = merge_options(current.clone(), changes).unwrap();
        assert_eq!(merged.model, "claude-y");
        assert_eq!(merged.effort, Effort::High);
        let unknown = json!({"apiKey": "x"}).as_object().unwrap().clone();
        assert!(merge_options(current, unknown).is_err());
    }
}
