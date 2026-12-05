//! The engine's side of managed runtimes (`crate::runtimes`): setting one up
//! the first time an extension needs it, with progress on the extension's
//! row and in the thread, and giving MCP servers, hooks and commands Muon's
//! copy when theirs isn't on PATH. With `runtimes.autoInstall` off, nothing
//! is downloaded and the missing program is reported as before.
//!
//! Guard hooks' runtimes are set up at launch instead of on first use.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};

use super::agent::Agent;
use super::{Engine, Inner};
use crate::hooks::{HookAction, HookOrigin};
use crate::mcp::{ServerOrigin, ServerSpec, ServerTransport};
use crate::preferences::keys;
use crate::protocol::{AgentEvent, AgentStatus, EngineEvent, GuardOff, RuntimeSetupPhase};
use crate::runtimes::{self, Managed, Progress, Resolution, Runtimes};

/// The runtimes and who is waiting for one to be set up.
pub(super) struct RuntimeState {
    runtimes: Runtimes,
    /// Per runtime, the extensions waiting for it (`None`: no extension),
    /// so each one's row shows the shared download's progress.
    waiting: Mutex<HashMap<String, Vec<Option<String>>>>,
}

impl RuntimeState {
    /// Runtimes installed under `root` (`~/.muon/runtimes`).
    pub(super) fn new(root: PathBuf) -> Self {
        // Tests never reach the network.
        #[cfg(not(test))]
        let runtimes = Runtimes::new(root);
        #[cfg(test)]
        let runtimes = Runtimes::offline(root);
        Self {
            runtimes,
            waiting: Mutex::default(),
        }
    }
}

/// The runtime problem's contribution, e.g. `runtimes.uv`.
fn contribution(runtime: &str) -> String {
    format!("runtimes.{runtime}")
}

impl Inner {
    fn auto_install_runtimes(&self) -> bool {
        self.prefs().bool(keys::AUTO_INSTALL_RUNTIMES)
    }

    /// Install `runtime` for `extension_id`, telling the UI how it goes. A
    /// failure becomes one of the extension's problems, with a Retry in the
    /// UI; success clears it.
    pub(super) async fn setup_runtime(
        &self,
        runtime: &str,
        extension_id: Option<&str>,
    ) -> Result<Managed, String> {
        let waiter = extension_id.map(str::to_owned);
        self.runtime_waiters(runtime, |list| list.push(waiter.clone()));
        self.runtime_event(
            runtime,
            &waiter,
            RuntimeSetupPhase::Downloading,
            Progress {
                received: 0,
                total: 0,
            },
            None,
        );
        let result = self
            .runtimes
            .runtimes
            .install(runtime, &|progress| {
                for waiter in self.runtime_waiters(runtime, |_| {}) {
                    self.runtime_event(
                        runtime,
                        &waiter,
                        RuntimeSetupPhase::Downloading,
                        progress,
                        None,
                    );
                }
            })
            .await;
        self.runtime_waiters(runtime, |list| {
            if let Some(at) = list.iter().position(|w| *w == waiter) {
                list.remove(at);
            }
        });
        let done = Progress {
            received: 0,
            total: 0,
        };
        match &result {
            Ok(_) => {
                self.runtime_event(runtime, &waiter, RuntimeSetupPhase::Ready, done, None);
                if let Some(id) = extension_id {
                    self.forget_extension_problems(id, &contribution(runtime));
                    self.guard_runtime_ready(id, runtime);
                }
            }
            Err(error) => {
                self.runtime_event(
                    runtime,
                    &waiter,
                    RuntimeSetupPhase::Failed,
                    done,
                    Some(error.clone()),
                );
                if let Some(id) = extension_id {
                    let message = format!("Couldn't set up {runtime}. {error}.");
                    self.record_extension_problem(id, &contribution(runtime), &message);
                }
            }
        }
        result
    }

    /// Run `change` on `runtime`'s waiters; returns them, each once.
    fn runtime_waiters(
        &self,
        runtime: &str,
        change: impl FnOnce(&mut Vec<Option<String>>),
    ) -> Vec<Option<String>> {
        let mut waiting = self.runtimes.waiting.lock().expect("waiting lock");
        let list = waiting.entry(runtime.to_owned()).or_default();
        change(list);
        let mut unique = list.clone();
        unique.sort();
        unique.dedup();
        unique
    }

    fn runtime_event(
        &self,
        runtime: &str,
        extension_id: &Option<String>,
        phase: RuntimeSetupPhase,
        progress: Progress,
        error: Option<String>,
    ) {
        self.emitter.engine_event(EngineEvent::RuntimeSetup {
            runtime: runtime.to_owned(),
            extension_id: extension_id.clone(),
            phase,
            received: progress.received,
            total: progress.total,
            error,
        });
    }

    /// `spec` using Muon's copy of any managed runtime it needs that isn't
    /// on PATH but is installed.
    pub(super) fn with_managed_runtimes(&self, spec: ServerSpec) -> ServerSpec {
        with_managed_runtimes(&self.runtimes.runtimes, spec)
    }

    /// Before `agent`'s MCP servers start: set up the managed runtimes they
    /// need, showing "Setting up uv for Web research…" as the agent's
    /// activity. Returns the servers whose runtime couldn't be set up, which
    /// the thread goes without (it gets a notice saying so).
    pub(super) async fn set_up_server_runtimes(
        &self,
        agent: &Agent,
        servers: &[ServerSpec],
    ) -> Vec<String> {
        if !self.auto_install_runtimes() {
            return Vec::new();
        }
        let mut failed = Vec::new();
        for spec in servers {
            let ServerTransport::Stdio {
                command, requires, ..
            } = &spec.transport
            else {
                continue;
            };
            let needed = std::iter::once(command)
                .chain(requires)
                .filter_map(|binary| match self.runtimes.runtimes.resolve(binary) {
                    Resolution::Installable { runtime } => Some(runtime),
                    _ => None,
                });
            let mut needed: Vec<String> = needed.collect();
            needed.sort();
            needed.dedup();
            let extension_id = match &spec.origin {
                ServerOrigin::Extension(id) => Some(id.as_str()),
                ServerOrigin::ProjectFile => None,
            };
            let user = self.runtime_user(extension_id, &spec.name);
            for runtime in needed {
                let activity = format!("Setting up {runtime} for {user}…");
                agent.set_status(&self.emitter, AgentStatus::Thinking, Some(activity));
                if let Err(error) = self.setup_runtime(&runtime, extension_id).await {
                    let message = format!(
                        "Couldn't set up {runtime} for {user}, so its tools aren't in this thread. \
                         {error}. Retry from Extensions; threads started after that get them."
                    );
                    agent.emit(&self.emitter, AgentEvent::Notice { message });
                    failed.push(spec.name.clone());
                    break;
                }
            }
        }
        failed
    }

    /// Who needs a runtime, in messages: the extension's name, or the
    /// project's server.
    fn runtime_user(&self, extension_id: Option<&str>, server: &str) -> String {
        match extension_id {
            Some(id) => self
                .extensions()
                .extension(id)
                .map_or_else(|| id.to_owned(), |e| e.display_name()),
            None => format!("the {server} MCP server"),
        }
    }

    /// The environment for a hook or command line that names a managed
    /// runtime (`uvx …`) not on PATH: Muon's copy, set up first if needed
    /// and allowed. Empty when nothing applies; an error when setting up
    /// failed.
    pub(super) async fn runtime_env_for(
        &self,
        command_line: &str,
        extension_id: Option<&str>,
    ) -> Result<Vec<(String, OsString)>, String> {
        let mut used = Vec::new();
        for resolution in self.runtimes.runtimes.named_in(command_line) {
            match resolution {
                Resolution::Managed(managed) => used.push(managed),
                Resolution::Installable { runtime } if self.auto_install_runtimes() => {
                    used.push(self.setup_runtime(&runtime, extension_id).await?);
                }
                // Not allowed to install: it fails as it would have.
                _ => {}
            }
        }
        Ok(if used.is_empty() {
            Vec::new()
        } else {
            runtimes::env_for(&used)
        })
    }
}

/// Set up the runtimes that extensions' guard hooks need, in the background
/// at launch: a guard has to be ready before the first call it checks, and
/// if it can't be, the user should see that before an agent runs.
pub(super) fn prepare_guards(inner: &Arc<Inner>) {
    let guards: Vec<(String, String)> = inner
        .extensions()
        .effective(None)
        .hooks()
        .iter()
        .filter(|spec| spec.fail_closed.is_some())
        .filter_map(|spec| match (&spec.origin, &spec.action) {
            (HookOrigin::Extension(id), HookAction::Command { command }) => {
                Some((id.clone(), command.clone()))
            }
            _ => None,
        })
        .collect();
    let weak = Arc::downgrade(inner);
    inner.runtime.spawn(async move {
        for (id, command) in guards {
            let Some(inner) = weak.upgrade() else { return };
            inner.prepare_guard(&id, &command).await;
        }
    });
}

impl Inner {
    /// Set up what one guard's command needs; mark the guard off if that
    /// fails, or if a runtime it needs is missing and mustn't be installed.
    pub(super) async fn prepare_guard(&self, id: &str, command: &str) {
        match self.runtime_env_for(command, Some(id)).await {
            Err(why) => self.set_guard(id, command, Err(&why)),
            Ok(_) if self.missing_runtime(command).is_some() => {
                self.set_guard(id, command, Err("not installed"));
            }
            Ok(_) => {}
        }
    }

    /// A managed runtime `command` names that's neither on PATH nor installed.
    fn missing_runtime(&self, command: &str) -> Option<String> {
        self.runtimes
            .runtimes
            .named_in(command)
            .into_iter()
            .find_map(|resolution| match resolution {
                Resolution::Installable { runtime } => Some(runtime),
                _ => None,
            })
    }

    /// Why a guard running `command` can't run, for its notice: the runtime
    /// it lacks when that's the cause, else the failure itself.
    pub(super) fn guard_off(&self, command: &str, why: &str) -> GuardOff {
        let runtime = self.missing_runtime(command);
        let reason = match &runtime {
            Some(runtime) if self.auto_install_runtimes() => {
                format!("couldn't set up {runtime}")
            }
            Some(runtime) => format!("{runtime} isn't installed"),
            None => why.to_owned(),
        };
        GuardOff { reason, runtime }
    }
}

/// `spec` with its command and `requires` pointed at Muon's copy of any
/// managed runtime that isn't on PATH but is installed, plus that runtime's
/// PATH and cache variables (the spec's own env wins).
fn with_managed_runtimes(runtimes: &Runtimes, mut spec: ServerSpec) -> ServerSpec {
    let ServerTransport::Stdio {
        command,
        env,
        requires,
        ..
    } = &mut spec.transport
    else {
        return spec;
    };
    let mut used: Vec<Managed> = Vec::new();
    for binary in std::iter::once(command).chain(requires.iter_mut()) {
        if let Resolution::Managed(managed) = runtimes.resolve(binary) {
            *binary = managed.program(binary).to_string_lossy().into_owned();
            if !used.contains(&managed) {
                used.push(managed);
            }
        }
    }
    if !used.is_empty() {
        for (key, value) in runtimes::env_for(&used) {
            env.entry(key)
                .or_insert_with(|| value.to_string_lossy().into_owned());
        }
    }
    spec
}

impl Engine {
    /// Set up a managed runtime now, e.g. Retry after a failed download.
    /// Progress arrives as `runtimeSetup` engine events for `extension_id`.
    pub async fn setup_runtime(&self, runtime: &str, extension_id: Option<&str>) -> Result<()> {
        self.inner
            .setup_runtime(runtime, extension_id)
            .await
            .map(|_| ())
            .map_err(|e| anyhow!(e))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    use serde_json::json;
    use tokio::sync::mpsc;

    use super::*;
    use crate::mcp::{McpManager, fixture};
    use crate::protocol::{EngineEvent, Envelope};

    /// Put an executable `uv` and `uvx` where Muon installs its copy; `uvx`
    /// runs `body`. Returns their folder.
    fn fake_install(runtimes: &Runtimes, body: &str) -> PathBuf {
        let version = &runtimes.provider_of("uvx").unwrap().version;
        let bin = runtimes.root().join("uv").join(version);
        std::fs::create_dir_all(&bin).unwrap();
        for (name, text) in [("uv", "#!/bin/sh\n"), ("uvx", body)] {
            let path = bin.join(name);
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        bin
    }

    /// The fixture server as an extension's `uvx`-run server.
    fn uvx_spec() -> ServerSpec {
        let (_, args, env) = fixture::command();
        ServerSpec {
            transport: ServerTransport::Stdio {
                command: "uvx".into(),
                args,
                env,
                requires: vec!["uvx".into()],
            },
            origin: ServerOrigin::Extension("muon.web-research".into()),
            ..fixture::spec("fetch")
        }
    }

    #[tokio::test]
    async fn an_mcp_server_that_requires_uvx_runs_with_muons_copy() {
        let home = tempfile::tempdir().unwrap();
        let runtimes = Runtimes::offline(home.path().join("runtimes"));
        let project = tempfile::tempdir().unwrap();
        let (events, _rx) = mpsc::unbounded_channel();
        let mcp = McpManager::new(events);

        // Not installed: left as written, so it reports what's missing.
        assert_eq!(with_managed_runtimes(&runtimes, uvx_spec()), uvx_spec());
        assert!(mcp.tools(project.path(), &[uvx_spec()]).await.is_empty());

        // Installed: the managed uvx (here a script that execs the fixture) runs it.
        let exe = std::env::current_exe().unwrap();
        let bin = fake_install(
            &runtimes,
            &format!("#!/bin/sh\nexec \"{}\" \"$@\"\n", exe.display()),
        );
        let spec = with_managed_runtimes(&runtimes, uvx_spec());
        let ServerTransport::Stdio {
            command,
            requires,
            env,
            ..
        } = &spec.transport
        else {
            unreachable!()
        };
        let uvx = bin.join("uvx").to_string_lossy().into_owned();
        assert_eq!(command, &uvx);
        assert_eq!(requires, std::slice::from_ref(&uvx));
        assert!(
            env["PATH"].starts_with(&*bin.to_string_lossy()),
            "{}",
            env["PATH"]
        );
        assert_eq!(
            env["UV_CACHE_DIR"],
            home.path().join("runtimes/uv-cache").to_string_lossy()
        );
        assert_eq!(
            env["FIXTURE_GREETING"], "hello from the env",
            "the spec's own env stays"
        );
        let tools = mcp.tools(project.path(), &[spec]).await;
        assert!(tools.iter().any(|t| t.name() == "mcp__fetch__echo"));
        mcp.shutdown();
    }

    #[test]
    fn servers_that_need_nothing_managed_are_unchanged() {
        let home = tempfile::tempdir().unwrap();
        let runtimes = Runtimes::offline(home.path().join("runtimes"));
        fake_install(&runtimes, "#!/bin/sh\n");
        let mut spec = fixture::spec("fixture");
        if let ServerTransport::Stdio { requires, .. } = &mut spec.transport {
            requires.push("gh".into());
        }
        assert_eq!(with_managed_runtimes(&runtimes, spec.clone()), spec);
        let http = ServerSpec {
            transport: ServerTransport::Http {
                url: "https://mcp.example.com".into(),
                headers: BTreeMap::new(),
            },
            ..fixture::spec("remote")
        };
        assert_eq!(with_managed_runtimes(&runtimes, http.clone()), http);
    }

    #[derive(Default)]
    struct Events(std::sync::Mutex<Vec<EngineEvent>>);

    impl crate::engine::EventSink for Events {
        fn emit(&self, _: &Envelope) {}
        fn engine_event(&self, event: &EngineEvent) {
            self.0.lock().unwrap().push(event.clone());
        }
    }

    impl Events {
        /// The `runtimeSetup` events once there are `count` of them; events
        /// reach the sink on another task.
        async fn setups_when(&self, count: usize) -> Vec<(RuntimeSetupPhase, Option<String>)> {
            for _ in 0..200 {
                if self.setups().len() >= count {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            self.setups()
        }

        fn setups(&self) -> Vec<(RuntimeSetupPhase, Option<String>)> {
            self.0
                .lock()
                .unwrap()
                .iter()
                .filter_map(|e| match e {
                    EngineEvent::RuntimeSetup {
                        phase,
                        extension_id,
                        ..
                    } => Some((*phase, extension_id.clone())),
                    _ => None,
                })
                .collect()
        }
    }

    fn engine(settings: serde_json::Value) -> (tempfile::TempDir, Engine, Arc<Events>) {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("settings.json"), settings.to_string()).unwrap();
        let events = Arc::new(Events::default());
        let engine = Engine::open(
            home.path().to_path_buf(),
            home.path().join("no-bundled-extensions"),
            events.clone(),
        )
        .unwrap();
        (home, engine, events)
    }

    #[tokio::test]
    async fn with_the_setting_off_nothing_is_downloaded() {
        let (_home, engine, events) = engine(json!({ "runtimes.autoInstall": false }));
        let env = engine
            .inner
            .runtime_env_for("uvx ruff format .", Some("acme.fmt"))
            .await;
        assert_eq!(
            env,
            Ok(Vec::new()),
            "the hook runs as it would have, and says uvx is missing"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(events.setups().is_empty());
    }

    #[tokio::test]
    async fn a_failed_setup_is_a_problem_with_a_retry_and_success_clears_it() {
        let (home, engine, events) = engine(json!({}));
        let error = engine
            .inner
            .runtime_env_for("uvx ruff format .", Some("acme.fmt"))
            .await
            .unwrap_err();
        assert!(error.contains("couldn't connect"), "{error}");
        let fmt = Some("acme.fmt".to_owned());
        assert_eq!(
            events.setups_when(2).await,
            [
                (RuntimeSetupPhase::Downloading, fmt.clone()),
                (RuntimeSetupPhase::Failed, fmt.clone())
            ]
        );
        let problems = engine.inner.extensions.runtime_problems.lock().unwrap()["acme.fmt"].clone();
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].contribution, "runtimes.uv");
        assert!(
            problems[0].message.starts_with("Couldn't set up uv. "),
            "{}",
            problems[0].message
        );

        // Retry, once uv is there (as if the download now worked): ready, and the problem goes.
        let bin = fake_install(&engine.inner.runtimes.runtimes, "#!/bin/sh\n");
        assert!(bin.starts_with(home.path().join("runtimes")));
        engine.setup_runtime("uv", Some("acme.fmt")).await.unwrap();
        assert_eq!(
            events.setups_when(4).await.last(),
            Some(&(RuntimeSetupPhase::Ready, fmt))
        );
        assert!(engine.inner.extensions.runtime_problems.lock().unwrap()["acme.fmt"].is_empty());

        // Installed: commands get Muon's copy first on PATH, without another setup.
        let before = events.setups().len();
        let env = engine
            .inner
            .runtime_env_for("uvx ruff", None)
            .await
            .unwrap();
        let path = &env.iter().find(|(k, _)| k == "PATH").unwrap().1;
        assert_eq!(std::env::split_paths(path).next(), Some(bin));
        assert_eq!(events.setups().len(), before);
    }

    fn guard_off(engine: &Engine, id: &str) -> Option<GuardOff> {
        engine
            .inner
            .hooks
            .guards_off
            .lock()
            .unwrap()
            .get(id)
            .cloned()
    }

    /// How many `extensionsChanged` events arrived, after giving them time
    /// to: they reach the sink on another task.
    async fn extensions_changed(events: &Events) -> usize {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let events = events.0.lock().unwrap();
        events
            .iter()
            .filter(|e| matches!(e, EngineEvent::ExtensionsChanged { .. }))
            .count()
    }

    #[tokio::test]
    async fn a_guard_whose_runtime_cant_be_set_up_is_off_from_launch() {
        let (_home, engine, events) = engine(json!({}));
        engine.inner.prepare_guard("acme.guard", "uvx guard").await;
        assert_eq!(
            guard_off(&engine, "acme.guard"),
            Some(GuardOff {
                reason: "couldn't set up uv".into(),
                runtime: Some("uv".into()),
            })
        );
        assert_eq!(
            extensions_changed(&events).await,
            1,
            "the UI refetches once"
        );
        // The same failure again changes nothing the UI shows.
        engine.inner.prepare_guard("acme.guard", "uvx guard").await;
        assert_eq!(extensions_changed(&events).await, 1);

        // Set up: the guard gets another chance, and its notice goes.
        fake_install(&engine.inner.runtimes.runtimes, "#!/bin/sh\n");
        engine
            .setup_runtime("uv", Some("acme.guard"))
            .await
            .unwrap();
        assert_eq!(guard_off(&engine, "acme.guard"), None);
        engine.inner.prepare_guard("acme.guard", "uvx guard").await;
        assert_eq!(guard_off(&engine, "acme.guard"), None);
    }

    #[tokio::test]
    async fn without_auto_install_a_missing_runtime_turns_the_guard_off_without_a_download() {
        let (_home, engine, events) = engine(json!({ "runtimes.autoInstall": false }));
        engine.inner.prepare_guard("acme.guard", "uvx guard").await;
        assert_eq!(
            guard_off(&engine, "acme.guard"),
            Some(GuardOff {
                reason: "uv isn't installed".into(),
                runtime: Some("uv".into()),
            })
        );
        assert!(events.setups().is_empty());
        // A guard that needs nothing Muon manages is left to fail when it runs.
        engine
            .inner
            .prepare_guard("acme.other", "sh guard.sh")
            .await;
        assert_eq!(guard_off(&engine, "acme.other"), None);
    }
}
