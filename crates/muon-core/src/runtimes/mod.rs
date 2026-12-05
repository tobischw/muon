//! Managed runtimes: programs that extensions need, like `uvx` and `node`,
//! which Muon downloads once into `~/.muon/runtimes/<name>/<version>/` when
//! they aren't on PATH, so extensions like Web research and Guardrails work
//! without the user installing anything.
//!
//! - **PATH first.** A user's own copy always wins; Muon's is only for what's
//!   missing. Only PATH's absolute folders count (see
//!   [`crate::child_env::absolute_entries`]).
//! - **Pinned and verified.** Each runtime is one pinned release per platform,
//!   from its project's official downloads, checked against a sha256 recorded
//!   in code. No install scripts run.
//! - **Once.** Concurrent first uses share one download.
//!
//! The runtimes are uv and Node; another is one more [`RuntimeSpec`].

mod install;
mod node;
#[cfg(test)]
mod tests;
mod uv;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// One runtime Muon can install: a pinned release with an archive per platform.
#[derive(Debug, Clone)]
pub struct RuntimeSpec {
    /// Its folder under the runtimes root, and its name in messages: `uv`.
    pub name: String,
    pub version: String,
    /// The programs it provides, all in the archive: `uv`, `uvx`.
    pub binaries: Vec<String>,
    /// The download URL with `{version}` and `{file}` placeholders.
    pub url_template: String,
    pub assets: Vec<Asset>,
    /// Variables set for programs that use the managed copy, each a folder
    /// relative to the runtimes root (its caches).
    pub env: Vec<(String, String)>,
}

/// The archive for one platform.
#[derive(Debug, Clone)]
pub struct Asset {
    /// A Rust target triple, e.g. `aarch64-apple-darwin`.
    pub target: String,
    pub file: String,
    /// Lowercase hex.
    pub sha256: String,
}

impl RuntimeSpec {
    fn asset(&self) -> Option<&Asset> {
        let target = current_target()?;
        self.assets.iter().find(|a| a.target == target)
    }

    fn url(&self, asset: &Asset) -> String {
        self.url_template
            .replace("{version}", &self.version)
            .replace("{file}", &asset.file)
    }
}

/// The target triple of this build, for picking an asset.
fn current_target() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Some("aarch64-apple-darwin"),
        ("macos", "x86_64") => Some("x86_64-apple-darwin"),
        ("linux", "aarch64") => Some("aarch64-unknown-linux-gnu"),
        ("linux", "x86_64") => Some("x86_64-unknown-linux-gnu"),
        _ => None,
    }
}

/// An installed managed runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Managed {
    /// Holds the runtime's programs.
    pub bin_dir: PathBuf,
    /// The spec's cache variables, as absolute paths.
    cache_env: Vec<(String, PathBuf)>,
}

impl Managed {
    pub fn program(&self, binary: &str) -> PathBuf {
        self.bin_dir.join(binary)
    }
}

/// The environment for a program that uses `runtimes`: their folders first
/// on PATH, then Muon's PATH (its absolute folders), and their cache folders.
pub fn env_for(runtimes: &[Managed]) -> Vec<(String, OsString)> {
    let path = crate::child_env::absolute_path();
    let dirs = runtimes.iter().map(|m| m.bin_dir.clone());
    let path = std::env::join_paths(dirs.chain(std::env::split_paths(&path))).unwrap_or(path);
    std::iter::once(("PATH".to_owned(), path))
        .chain(runtimes.iter().flat_map(|m| {
            m.cache_env
                .iter()
                .map(|(key, dir)| (key.clone(), dir.clone().into_os_string()))
        }))
        .collect()
}

/// Where a program comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// The user's own copy.
    OnPath(PathBuf),
    /// Muon's copy, already installed.
    Managed(Managed),
    /// A managed runtime provides it, but it isn't installed yet.
    Installable { runtime: String },
    /// Not on PATH, and not something Muon manages.
    Missing,
}

/// How a download is going, for progress in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub received: u64,
    /// 0 when the server didn't say.
    pub total: u64,
}

/// One per runtime: held while installing, so concurrent first uses
/// download once. Holds the last failure and when it happened.
type Slot = Arc<tokio::sync::Mutex<Option<(Instant, String)>>>;

/// Installs and finds managed runtimes under one root.
pub struct Runtimes {
    root: PathBuf,
    specs: Vec<RuntimeSpec>,
    client: reqwest::Client,
    /// Overrides `$PATH` for lookups; tests use it.
    search_path: Option<OsString>,
    slots: Mutex<HashMap<String, Slot>>,
}

impl Runtimes {
    /// Muon's runtimes (uv and Node), installed under `root` (`~/.muon/runtimes`).
    pub fn new(root: PathBuf) -> Self {
        Self::with_specs(root, vec![uv::spec(), node::spec()])
    }

    /// uv with downloads that fail at once, so tests never reach the network,
    /// and a PATH with nothing on it, so the machine's own uv doesn't change
    /// what they see. Node isn't managed here: engine tests run the bundled
    /// Guardrails with the machine's own `node`, as before, and test a
    /// runtime that can't be set up through uv.
    #[cfg(test)]
    pub fn offline(root: PathBuf) -> Self {
        let nowhere = RuntimeSpec {
            url_template: "http://127.0.0.1:9/{version}/{file}".into(),
            ..uv::spec()
        };
        Self::with_specs(root, vec![nowhere]).with_search_path("/nonexistent/muon-test-path")
    }

    pub fn with_specs(root: PathBuf, specs: Vec<RuntimeSpec>) -> Self {
        Self {
            root,
            specs,
            client: install::client(),
            search_path: None,
            slots: Mutex::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_search_path(mut self, path: impl Into<OsString>) -> Self {
        self.search_path = Some(path.into());
        self
    }

    #[cfg(test)]
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// The runtime that provides `binary`, if Muon manages one.
    pub fn provider_of(&self, binary: &str) -> Option<&RuntimeSpec> {
        self.specs
            .iter()
            .find(|s| s.binaries.iter().any(|b| b == binary))
    }

    /// The user's copy if it's on PATH, else Muon's if installed.
    pub fn resolve(&self, binary: &str) -> Resolution {
        // A path names a file of its own; PATH and Muon's copies don't apply.
        if binary.contains('/') {
            return Resolution::Missing;
        }
        if let Some(path) = self.on_path(binary) {
            return Resolution::OnPath(path);
        }
        match self.provider_of(binary) {
            Some(spec) => match self.installed(spec) {
                Some(managed) => Resolution::Managed(managed),
                None => Resolution::Installable {
                    runtime: spec.name.clone(),
                },
            },
            None => Resolution::Missing,
        }
    }

    /// Managed runtimes a shell command line names as a word (`uvx ruff`,
    /// `cd x && uv run y`) that aren't on PATH, each with whether it's
    /// installed. Hooks and commands don't declare what they need, so this
    /// is how they get it.
    pub fn named_in(&self, command_line: &str) -> Vec<Resolution> {
        let mut found: Vec<Resolution> = Vec::new();
        for word in shell_words(command_line) {
            let resolution = match self.resolve(word) {
                Resolution::OnPath(_) | Resolution::Missing => continue,
                other => other,
            };
            if !found.contains(&resolution) {
                found.push(resolution);
            }
        }
        found
    }

    /// Install `runtime` unless it's there, reporting download progress.
    /// Callers that arrive while another installs wait for it and share its
    /// result, so a failure isn't retried by each of them.
    pub async fn install(
        &self,
        runtime: &str,
        on_progress: &(dyn Fn(Progress) + Send + Sync),
    ) -> Result<Managed, String> {
        let spec = self
            .specs
            .iter()
            .find(|s| s.name == runtime)
            .ok_or_else(|| format!("Muon doesn't manage a runtime called {runtime}"))?;
        let arrived = Instant::now();
        let slot = self
            .slots
            .lock()
            .expect("slots lock")
            .entry(spec.name.clone())
            .or_default()
            .clone();
        let mut last_failure = slot.lock().await;
        if let Some(managed) = self.installed(spec) {
            return Ok(managed);
        }
        if let Some((at, message)) = &*last_failure
            && *at >= arrived
        {
            return Err(message.clone());
        }
        let asset = spec.asset().ok_or_else(|| {
            format!(
                "Muon can't install {} on this platform ({} {})",
                spec.name,
                std::env::consts::OS,
                std::env::consts::ARCH
            )
        })?;
        let result = install::install(
            &self.client,
            &self.root,
            spec,
            asset,
            &spec.url(asset),
            on_progress,
        )
        .await
        .and_then(|()| {
            self.installed(spec)
                .ok_or_else(|| format!("{} installed but can't be found", spec.name))
        });
        match &result {
            Ok(_) => *last_failure = None,
            Err(message) => *last_failure = Some((Instant::now(), message.clone())),
        }
        result
    }

    /// The pinned version's folder, when every program in it is there.
    fn installed(&self, spec: &RuntimeSpec) -> Option<Managed> {
        let bin_dir = self.root.join(&spec.name).join(&spec.version);
        spec.binaries
            .iter()
            .all(|b| is_executable(&bin_dir.join(b)))
            .then(|| Managed {
                bin_dir,
                cache_env: spec
                    .env
                    .iter()
                    .map(|(key, dir)| (key.clone(), self.root.join(dir)))
                    .collect(),
            })
    }

    fn on_path(&self, binary: &str) -> Option<PathBuf> {
        let path = match &self.search_path {
            Some(path) => crate::child_env::absolute_entries(path),
            None => crate::child_env::absolute_path(),
        };
        std::env::split_paths(&path)
            .map(|dir| dir.join(binary))
            .find(|candidate| is_executable(candidate))
    }
}

/// Every word of a command line, split on whitespace, quotes and shell
/// operators. Rough, but it only has to spot program names.
fn shell_words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| c.is_whitespace() || ";|&()<>`'\"$".contains(c))
        .filter(|w| !w.is_empty())
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
