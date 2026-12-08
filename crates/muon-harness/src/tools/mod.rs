//! Local tools the model can call.
//!
//! Every tool validates its input by deserializing into a typed struct, so a
//! malformed call becomes an error result the model can correct. Delegation to
//! subagents is not a tool here; the engine handles it (see `engine::delegate`).

// Helpers return a ready-made error result as `Err(ToolOutput)`. That's a rare
// path, so the large error type is fine.
#![allow(clippy::result_large_err)]

mod artifact_lookup;
mod edits;
mod focused;
mod fs;
mod loose_match;
mod outline;
mod page_server;
mod process;
pub(crate) mod protected;
mod reads;
pub use reads::ReadLedger;
mod screenshot;
mod search;

pub use search::search_contents;
mod shell;
// Extension shell calls return the same output as the agent's shell tool.
#[doc(hidden)]
pub use shell::output_text as capped_output;
mod skill;
mod terminal;

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::processes::Scope;
use crate::protocol::{ARTIFACT_PREFIX, Patch};
use crate::skills::SkillBook;

/// What a call can do, which decides whether it needs permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Edit,
    Execute,
}

/// Where an agent's paths resolve: its worktree, and its thread's artifacts
/// folder for paths that start with `artifact:`.
#[derive(Debug, Clone)]
pub struct Roots {
    pub cwd: PathBuf,
    pub artifacts: PathBuf,
}

impl Roots {
    /// Resolve a model-supplied path, refusing anything outside both roots.
    pub fn resolve(&self, raw: &str) -> Result<PathBuf, String> {
        self.resolve_with(raw, confine_path)
    }

    /// Like `resolve`, for a file about to be read. An `artifact:` path that
    /// doesn't exist falls back to the one artifact with that file name
    /// (agents drop the `attachments/` folder), returned with the path it
    /// was found at; with none or several, the error suggests paths. Writes
    /// never do this: there a missing path means "create it here".
    pub fn resolve_for_read(&self, raw: &str) -> Result<(PathBuf, Option<String>), String> {
        let path = self.resolve(raw)?;
        if path.exists() || !raw.starts_with(ARTIFACT_PREFIX) {
            return Ok((path, None));
        }
        match artifact_lookup::find(self, raw) {
            artifact_lookup::Found::Moved { path, shown } => Ok((path, Some(shown))),
            artifact_lookup::Found::Missing(message) => Err(message),
        }
    }

    /// Like `resolve`, for a path about to be written: also refuses `.git`.
    pub fn resolve_for_write(&self, raw: &str) -> Result<PathBuf, String> {
        self.resolve_with(raw, confine_for_write)
    }

    fn resolve_with(
        &self,
        raw: &str,
        confine: fn(&Path, &str) -> Result<PathBuf, String>,
    ) -> Result<PathBuf, String> {
        if let Some(rest) = raw.strip_prefix(ARTIFACT_PREFIX) {
            std::fs::create_dir_all(&self.artifacts)
                .map_err(|e| format!("Cannot create the artifacts folder: {e}"))?;
            let rest = rest.trim_start_matches('/');
            return confine(&self.artifacts, if rest.is_empty() { "." } else { rest });
        }
        // Absolute paths into the artifacts folder, e.g. from `$MUON_ARTIFACTS` in command output.
        if Path::new(raw).is_absolute()
            && let Ok(path) = confine(&self.artifacts, raw)
        {
            return Ok(path);
        }
        confine(&self.cwd, raw)
    }

    /// How a resolved path is shown: worktree-relative, or `artifact:`-prefixed.
    pub fn display(&self, path: &Path) -> String {
        // Accept the folder as given or with symlinks resolved (/var vs /private/var on macOS).
        let canonical = self
            .artifacts
            .canonicalize()
            .unwrap_or_else(|_| self.artifacts.clone());
        match path
            .strip_prefix(&canonical)
            .or_else(|_| path.strip_prefix(&self.artifacts))
        {
            Ok(rest) => format!("{ARTIFACT_PREFIX}{}", rest.display()),
            Err(_) => display_path(&self.cwd, path),
        }
    }
}

pub struct ToolContext {
    pub roots: Roots,
    pub cancel: CancellationToken,
    /// Default time limit for shell commands.
    pub command_timeout: std::time::Duration,
    /// Where shell commands run and are tracked, and whose they are.
    pub processes: Scope,
    /// The agent's reads, with efficient reads on (`agent.efficientReads`);
    /// `None` reads and edits files whole, as before.
    pub reads: Option<Arc<ReadLedger>>,
}

impl ToolContext {
    fn resolve(&self, raw: &str) -> Result<PathBuf, ToolOutput> {
        self.roots.resolve(raw).map_err(ToolOutput::error)
    }

    fn resolve_for_read(&self, raw: &str) -> Result<(PathBuf, Option<String>), ToolOutput> {
        self.roots.resolve_for_read(raw).map_err(ToolOutput::error)
    }

    fn resolve_for_write(&self, raw: &str) -> Result<PathBuf, ToolOutput> {
        self.roots.resolve_for_write(raw).map_err(ToolOutput::error)
    }

    fn display(&self, path: &Path) -> String {
        self.roots.display(path)
    }

    /// A context rooted at `dir`, with artifacts in `dir/.artifacts`.
    #[cfg(any(test, feature = "testing"))]
    pub fn in_dir(dir: &Path) -> Self {
        let roots = Roots {
            cwd: dir.to_path_buf(),
            artifacts: dir.join(".artifacts"),
        };
        let processes = Scope {
            processes: crate::processes::Processes::new(Arc::new(())),
            owner: crate::processes::Owner {
                agent: "a_test".into(),
                thread: "t_test".into(),
                call: None,
            },
            cwd: roots.cwd.clone(),
            env: shell_env(&roots),
            log_dir: dir.join(".processes"),
        };
        Self {
            roots,
            cancel: CancellationToken::new(),
            command_timeout: std::time::Duration::from_secs(120),
            processes,
            reads: None,
        }
    }
}

/// The environment shell commands get on top of Muon's own.
pub fn shell_env(roots: &Roots) -> Vec<(String, OsString)> {
    vec![(
        "MUON_ARTIFACTS".into(),
        roots.artifacts.clone().into_os_string(),
    )]
}

/// How a pending call is shown in the UI and in permission prompts.
pub struct CallView {
    pub title: String,
    pub detail: Option<String>,
}

pub struct ToolOutput {
    pub ok: bool,
    /// Sent back to the model.
    pub content: String,
    /// Very short, for the UI row ("42 lines", "+3 −1", "exit 0").
    pub summary: String,
    /// The change a file edit made, shown inline in the transcript.
    pub patch: Option<Patch>,
    /// Worktree-relative images the call produced or read, previewed in the UI.
    pub images: Vec<String>,
    /// An image the model should see alongside `content`.
    pub image_for_model: Option<ModelImage>,
}

pub struct ModelImage {
    pub media_type: &'static str,
    pub base64: String,
}

impl ToolOutput {
    pub fn ok(content: impl Into<String>, summary: impl Into<String>) -> Self {
        Self::new(true, content.into(), summary.into())
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self::new(false, message.into(), "error".into())
    }

    fn new(ok: bool, content: String, summary: String) -> Self {
        Self {
            ok,
            content,
            summary,
            patch: None,
            images: Vec::new(),
            image_for_model: None,
        }
    }

    pub fn with_patch(mut self, patch: Patch) -> Self {
        self.patch = Some(patch);
        self
    }

    pub fn with_images(mut self, images: Vec<String>) -> Self {
        self.images = images;
        self
    }

    pub fn with_image_for_model(mut self, image: ModelImage) -> Self {
        self.image_for_model = Some(image);
        self
    }
}

#[async_trait]
pub trait Tool: Send + Sync {
    // `&str` rather than `&'static str`: MCP tools are named at runtime.
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn input_schema(&self) -> Value;
    /// What this call can do, which decides whether it needs permission.
    fn access(&self, input: &Value) -> Access;
    /// The shell command a call runs, which read-only checks and "Always
    /// allow" command rules match. Only shell tools have one; a `command`
    /// field elsewhere is the tool's business. Execute calls without one are
    /// allowed by tool name instead.
    fn command<'a>(&self, _input: &'a Value) -> Option<&'a str> {
        None
    }
    /// Every call asks the user, whatever the agent's mode and rules, and
    /// can't be always allowed: typing into the user's own shell.
    fn always_asks(&self) -> bool {
        false
    }
    fn view(&self, input: &Value) -> CallView;
    /// What the call is for, in the agent's own words, from tools whose
    /// input asks for it: shown in place of the view's title, which says
    /// what the call literally does (and stays what permission prompts show).
    fn stated_purpose(&self, _input: &Value) -> Option<String> {
        None
    }
    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput;
    /// The definition with efficient reads on, for the few tools it changes.
    fn efficient_definition(&self) -> Option<Value> {
        None
    }
}

/// The tools of an agent's MCP servers, shared by every clone of its set.
type McpTools = Arc<[Arc<dyn Tool>]>;

/// The set of tools available to an agent.
pub struct ToolSet {
    tools: Vec<Arc<dyn Tool>>,
    /// Tools from MCP servers. They're known only once the servers have
    /// started, which is async, so the engine adds them before the agent's
    /// first step. After that they change only at the start of a turn, and
    /// only once a server was added, keeping definitions byte-stable.
    mcp: RwLock<Option<McpTools>>,
    /// Agents that must not change anything never get MCP tools.
    mcp_offered: bool,
    /// A server was added since the MCP tools were loaded.
    mcp_stale: AtomicBool,
    /// The skills its `skill` tool loads, kept current by the engine.
    skills: Option<SkillBook>,
}

impl Clone for ToolSet {
    fn clone(&self) -> Self {
        Self {
            tools: self.tools.clone(),
            mcp: RwLock::new(self.mcp_tools()),
            mcp_offered: self.mcp_offered,
            mcp_stale: AtomicBool::new(self.mcp_stale.load(Ordering::SeqCst)),
            skills: self.skills.clone(),
        }
    }
}

impl ToolSet {
    /// Always with the `skill` tool, so skills added while the agent runs
    /// can be loaded without changing its tool definitions.
    pub fn standard(skills: SkillBook) -> Self {
        let tools: Vec<Arc<dyn Tool>> = vec![
            Arc::new(fs::ReadFile),
            Arc::new(fs::WriteFile),
            Arc::new(fs::EditFile),
            Arc::new(search::Glob),
            Arc::new(search::Grep),
            Arc::new(shell::Bash),
            Arc::new(process::ProcessOutput),
            Arc::new(process::StopProcess),
            Arc::new(terminal::TerminalInput),
            Arc::new(screenshot::Screenshot),
            Arc::new(skill::SkillTool::new(skills.clone())),
        ];
        Self {
            tools,
            mcp: RwLock::new(None),
            mcp_offered: true,
            mcp_stale: AtomicBool::new(false),
            skills: Some(skills),
        }
    }

    /// Reading and searching only, for agents that must not change anything.
    /// MCP tools can do anything, so they never join.
    pub fn read_only() -> Self {
        Self {
            tools: vec![
                Arc::new(fs::ReadFile),
                Arc::new(search::Glob),
                Arc::new(search::Grep),
            ],
            mcp: RwLock::new(None),
            mcp_offered: false,
            mcp_stale: AtomicBool::new(false),
            skills: None,
        }
    }

    /// The skills of an agent that has the `skill` tool.
    pub fn skills(&self) -> Option<&SkillBook> {
        self.skills.as_ref()
    }

    /// Whether the MCP tools should be (re)loaded now: before the first
    /// step, and at the start of a turn (`turn_start`) after a server was
    /// added. Mid-turn they stay as they are.
    pub fn wants_mcp_tools(&self, turn_start: bool) -> bool {
        if !self.mcp_offered {
            return false;
        }
        let loaded = self.mcp.read().expect("mcp tools lock").is_some();
        !loaded || (turn_start && self.mcp_stale.swap(false, Ordering::SeqCst))
    }

    /// Set the tools of the agent's MCP servers, replacing any earlier list.
    pub fn set_mcp_tools(&self, tools: Vec<Arc<dyn Tool>>) {
        if self.mcp_offered {
            *self.mcp.write().expect("mcp tools lock") = Some(tools.into());
        }
    }

    /// A server was added: reload the MCP tools at the next turn's start.
    pub fn reload_mcp_tools_next_turn(&self) {
        self.mcp_stale.store(true, Ordering::SeqCst);
    }

    fn mcp_tools(&self) -> Option<McpTools> {
        self.mcp.read().expect("mcp tools lock").clone()
    }

    fn all(&self) -> Vec<Arc<dyn Tool>> {
        let mcp = self.mcp_tools();
        self.tools
            .iter()
            .chain(mcp.iter().flat_map(|tools| tools.iter()))
            .cloned()
            .collect()
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        if let Some(tool) = self.tools.iter().find(|t| t.name() == name) {
            return Some(tool.clone());
        }
        let mcp = self.mcp_tools()?;
        mcp.iter().find(|t| t.name() == name).cloned()
    }

    /// Definitions for the Messages API `tools` array, as they read with
    /// efficient reads on or off.
    pub fn definitions(&self, efficient_reads: bool) -> Vec<Value> {
        self.all()
            .into_iter()
            .map(|t| {
                efficient_reads
                    .then(|| t.efficient_definition())
                    .flatten()
                    .unwrap_or_else(|| definition(t.name(), t.description(), t.input_schema()))
            })
            .collect()
    }
}

/// A client tool definition, streamed eagerly (inputs are validated on our side).
pub fn definition(name: &str, description: &str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "input_schema": input_schema,
        "eager_input_streaming": true,
    })
}

/// Deserialize a tool input, turning schema mismatches into a readable error.
pub fn parse_input<T: DeserializeOwned>(input: Value) -> Result<T, ToolOutput> {
    serde_json::from_value(input).map_err(|e| ToolOutput::error(format!("Invalid input: {e}")))
}

/// Most symlinks followed while resolving one path, so link loops end.
const MAX_SYMLINK_HOPS: usize = 40;

/// Resolve a model-supplied path against `cwd`, refusing anything outside it.
pub fn confine_path(cwd: &Path, raw: &str) -> Result<PathBuf, String> {
    confine(cwd, raw).map(|(_, path)| path)
}

/// Like `confine_path`, and also refuses paths inside git's internal data:
/// writing there can make git run commands (hooks, `core.fsmonitor` in
/// `.git/config`), and replacing a worktree's `.git` file repoints it.
fn confine_for_write(cwd: &Path, raw: &str) -> Result<PathBuf, String> {
    let (root, path) = confine(cwd, raw)?;
    let inside = path.strip_prefix(&root).unwrap_or(&path);
    if inside.components().any(|c| is_git_dir_name(c.as_os_str())) {
        return Err(format!(
            "{raw} is inside .git, which can't be edited directly. Use git commands instead."
        ));
    }
    Ok(path)
}

/// The real root and the real path, with every symlink resolved. Credentials,
/// Muon's data and shell startup files stay out of reach even inside the
/// root, for a project opened at `~`.
fn confine(cwd: &Path, raw: &str) -> Result<(PathBuf, PathBuf), String> {
    let root = resolve_symlinks(cwd)?;
    // `join` keeps `raw` as is when it's absolute.
    let path = resolve_symlinks(&cwd.join(raw))?;
    if !path.starts_with(&root) {
        return Err(format!(
            "{raw} is outside the working directory {}",
            cwd.display()
        ));
    }
    if protected::is_protected(&root, &path) {
        return Err(format!(
            "{raw} holds credentials, Muon's data or shell startup files, which agents can't \
             read or change. Ask the user to do it."
        ));
    }
    Ok((root, path))
}

/// `path` made absolute with `.`, `..` and every symlink resolved, like
/// `realpath`, except that missing components are kept as written. A dangling
/// link resolves to its target, so it can't point a new file outside the root.
pub(crate) fn resolve_symlinks(path: &Path) -> Result<PathBuf, String> {
    let absolute = std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut pending = components_reversed(&absolute);
    let mut resolved = PathBuf::from("/");
    let mut hops = 0;
    while let Some(name) = pending.pop() {
        if name == ".." {
            resolved.pop();
            continue;
        }
        let next = resolved.join(&name);
        // Fails for anything but a symlink, including missing files.
        let Ok(target) = std::fs::read_link(&next) else {
            resolved = next;
            continue;
        };
        hops += 1;
        if hops > MAX_SYMLINK_HOPS {
            return Err(format!(
                "{} has too many levels of symlinks",
                path.display()
            ));
        }
        if target.is_absolute() {
            resolved = PathBuf::from("/");
        }
        pending.extend(components_reversed(&target));
    }
    Ok(resolved)
}

/// Path components as a stack (last component first), without `/` and `.`.
/// A real component can't be named `..`, so it marks parent steps.
fn components_reversed(path: &Path) -> Vec<OsString> {
    path.components()
        .rev()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_owned()),
            Component::ParentDir => Some("..".into()),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => None,
        })
        .collect()
}

/// `.git` in any letter case (macOS file systems ignore case), also with the
/// invisible characters HFS+ drops from names.
fn is_git_dir_name(name: &OsStr) -> bool {
    let visible: String = name
        .to_string_lossy()
        .chars()
        .filter(|c| !is_hfs_ignorable(*c))
        .collect();
    visible.eq_ignore_ascii_case(".git")
}

fn is_hfs_ignorable(c: char) -> bool {
    matches!(c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}')
}

/// Path relative to `cwd` for display.
pub fn display_path(cwd: &Path, path: &Path) -> String {
    let root = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    path.strip_prefix(&root)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// Keep the head and tail of long output.
pub fn truncate_middle(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let half = max_chars / 2;
    let head: String = text.chars().take(half).collect();
    let tail: String = text
        .chars()
        .rev()
        .take(half)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let omitted = text.chars().count() - 2 * half;
    format!("{head}\n… {omitted} characters omitted …\n{tail}")
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_path_stays_inside_cwd() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path();
        assert!(confine_path(cwd, "src/new.rs").is_ok());
        std::fs::write(cwd.join("exists.txt"), "").unwrap();
        assert!(
            confine_path(cwd, "exists.txt")
                .unwrap()
                .ends_with("exists.txt")
        );
        assert!(confine_path(cwd, "a/../b.txt").is_ok());
        assert!(confine_path(cwd, "../escape.txt").is_err());
        assert!(confine_path(cwd, "/etc/passwd").is_err());
    }

    #[test]
    fn symlinks_cannot_lead_outside_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let cwd = dir.path();
        let link =
            |target: &Path, name: &str| std::os::unix::fs::symlink(target, cwd.join(name)).unwrap();
        link(&outside.path().join("missing.txt"), "dangling");
        link(outside.path(), "dir_out");
        link(Path::new("loop_b"), "loop_a");
        link(Path::new("loop_a"), "loop_b");
        std::fs::create_dir(cwd.join("real")).unwrap();
        link(Path::new("real/new.txt"), "dangling_in");
        assert!(confine_path(cwd, "dangling").is_err());
        assert!(confine_path(cwd, "dir_out/new.txt").is_err());
        assert!(confine_path(cwd, "loop_a").is_err());
        let inside = confine_path(cwd, "dangling_in").unwrap();
        assert!(inside.ends_with("real/new.txt"));
    }

    #[test]
    fn roots_route_artifact_paths_to_the_artifacts_folder() {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots {
            cwd: dir.path().join("work"),
            artifacts: dir.path().join("artifacts"),
        };
        std::fs::create_dir_all(&roots.cwd).unwrap();

        let artifact = roots.resolve("artifact:notes/plan.md").unwrap();
        assert!(artifact.starts_with(roots.artifacts.canonicalize().unwrap()));
        assert_eq!(roots.display(&artifact), "artifact:notes/plan.md");
        assert!(roots.resolve("artifact:../work/escape.md").is_err());

        let file = roots.resolve("src/lib.rs").unwrap();
        assert_eq!(roots.display(&file), "src/lib.rs");
    }

    #[test]
    fn truncate_middle_keeps_both_ends() {
        let out = truncate_middle(&"a".repeat(50).to_string().replace("aaaaa", "abcde"), 10);
        assert!(out.starts_with("abcde"));
        assert!(out.contains("omitted"));
    }
}
