//! On-disk state under `~/.muon`.
//!
//! ```text
//! config.json                    API keys per provider (mode 0600)
//! settings.json                  preferences, see preferences.rs
//! providers/<id>.json            user-installed model providers
//! extensions/state.json          installed extensions, see extensions/state.rs
//! extensions/<id>@<version>/     an installed extension
//! skills/<name>/SKILL.md         the user's own skills
//! agents/<id>.json               the user's own external agents
//! models/<provider>.json         each provider's last fetched model list
//! projects.json                  opened folders
//! rules/<project>.json           "Always allow" permission rules
//! projects/<project>/context.json the project's context document
//! projects/<project>/extensions.json the project's extension overrides
//! projects/<project>/folders.json  folders grouping its threads in the sidebar
//! threads/<thread>/events.jsonl  every event of the thread and its subagents
//! threads/<thread>/thread.json   conversation history needed to resume
//! threads/<thread>/artifacts/    session artifacts (never committed)
//! threads/<thread>/subagents/    each subagent's conversation, so it can be resumed
//! worktrees/…                    git worktrees, one per thread
//! ```

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::history::EventHistory;
use crate::permissions::ProjectRules;
use crate::protocol::{
    AgentEvent, AgentId, AgentInfo, AgentStatus, Envelope, Project, ProjectContext, ProjectId,
    ThreadFolder,
};

/// Secrets only. Preferences live in settings.json, which users edit.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// Keyed by provider id.
    #[serde(default)]
    pub api_keys: BTreeMap<String, String>,
    /// The Anthropic key from before there were other providers; moved to
    /// `api_keys` when read.
    #[serde(default, skip_serializing)]
    api_key: Option<String>,
}

/// Everything needed to continue or fork a thread after a restart.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadRecord {
    pub info: AgentInfo,
    /// The commit the thread's branch started from, for diffs.
    pub base_sha: Option<String>,
    /// Messages API history.
    pub messages: Vec<Value>,
    /// `messages.len()` after each completed turn; index = turn - 1.
    pub turn_ends: Vec<usize>,
    /// Checkpoint commit per turn.
    pub checkpoints: BTreeMap<u32, String>,
    /// Moved to Done.
    #[serde(default)]
    pub archived: bool,
    /// Kept on top and never auto-archived.
    #[serde(default)]
    pub pinned: bool,
    /// Renamed by the user, so never named automatically again.
    #[serde(default)]
    pub title_locked: bool,
    /// The sidebar folder it's in; `None` at the top level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
    /// Moved by the user, so never moved automatically again.
    #[serde(default)]
    pub folder_locked: bool,
}

/// A subagent's conversation and how it ended, kept so it can be resumed.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentRecord {
    pub info: AgentInfo,
    pub messages: Vec<Value>,
    pub status: AgentStatus,
    /// Its last report, once it has finished at least once.
    pub report: Option<String>,
}

pub struct Store {
    root: PathBuf,
    logs: Mutex<HashMap<AgentId, BufWriter<File>>>,
    /// Held across read-modify-write of rules files, so concurrent
    /// "Always allow" answers don't overwrite each other.
    rules_lock: Mutex<()>,
    /// The same for folders files.
    folders_lock: Mutex<()>,
    /// Threads deleted this session. Late events (a process's final record, a
    /// delta still in flight) must not bring their folder back.
    deleted: Mutex<HashSet<AgentId>>,
}

impl Store {
    pub fn open(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(root.join("threads"))
            .with_context(|| format!("cannot create {}", root.display()))?;
        fs::create_dir_all(root.join("rules"))?;
        Ok(Self {
            root,
            logs: Mutex::new(HashMap::new()),
            deleted: Mutex::default(),
            rules_lock: Mutex::new(()),
            folders_lock: Mutex::new(()),
        })
    }

    pub fn default_root() -> PathBuf {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".muon")
    }

    pub fn worktrees_dir(&self) -> PathBuf {
        self.root.join("worktrees")
    }

    pub fn config(&self) -> Config {
        let mut config: Config = read_json(&self.root.join("config.json")).unwrap_or_default();
        if let Some(key) = config.api_key.take() {
            config.api_keys.entry("anthropic".into()).or_insert(key);
            if let Err(e) = self.save_config(&config) {
                tracing::warn!("couldn't move the API key to the new format: {e:#}");
            }
        }
        config
    }

    /// Created owner-only (0600) from the start, so the key is never readable by others.
    pub fn save_config(&self, config: &Config) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(config)?;
        write_atomic(&self.root.join("config.json"), &bytes, OWNER_ONLY)
    }

    pub fn providers_dir(&self) -> PathBuf {
        self.root.join("providers")
    }

    /// Installed extensions and their state.json.
    pub fn extensions_dir(&self) -> PathBuf {
        self.root.join("extensions")
    }

    /// A project's extension overrides, kept on this machine, not in the repo.
    pub fn project_extensions_path(&self, project: &ProjectId) -> PathBuf {
        self.root
            .join("projects")
            .join(project)
            .join("extensions.json")
    }

    /// Programs Muon downloads for extensions that need them, like uv.
    pub fn runtimes_dir(&self) -> PathBuf {
        self.root.join("runtimes")
    }

    /// The user's own skills, ahead of `~/.claude/skills`.
    pub fn skills_dir(&self) -> PathBuf {
        self.root.join("skills")
    }

    /// The user's own external agents, one JSON file each (docs/external-agents.md §5).
    pub fn agents_dir(&self) -> PathBuf {
        self.root.join("agents")
    }

    /// The last model list fetched for a provider.
    pub fn model_cache<T: DeserializeOwned>(&self, provider: &str) -> Option<T> {
        read_json(&self.model_cache_path(provider))
    }

    pub fn save_model_cache<T: Serialize>(&self, provider: &str, models: &T) -> Result<()> {
        let path = self.model_cache_path(provider);
        fs::create_dir_all(path.parent().expect("cache path has a parent"))?;
        write_json(&path, models)
    }

    fn model_cache_path(&self, provider: &str) -> PathBuf {
        self.root.join("models").join(format!("{provider}.json"))
    }

    pub fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    /// The raw settings.json text; empty if there is none yet.
    pub fn settings_text(&self) -> String {
        fs::read_to_string(self.settings_path()).unwrap_or_default()
    }

    pub fn save_settings_text(&self, text: &str) -> Result<()> {
        write_atomic(&self.settings_path(), text.as_bytes(), DEFAULT_MODE)
    }

    pub fn project_context(&self, project: &ProjectId) -> Option<ProjectContext> {
        read_json(&self.project_context_path(project))
    }

    pub fn save_project_context(
        &self,
        project: &ProjectId,
        context: &ProjectContext,
    ) -> Result<()> {
        let path = self.project_context_path(project);
        fs::create_dir_all(path.parent().expect("context path has a parent"))?;
        write_json(&path, context)
    }

    fn project_context_path(&self, project: &ProjectId) -> PathBuf {
        self.root
            .join("projects")
            .join(project)
            .join("context.json")
    }

    pub fn folders(&self, project: &ProjectId) -> Vec<ThreadFolder> {
        read_json(&self.folders_path(project)).unwrap_or_default()
    }

    /// Change a project's folders in place and return the result. `change`
    /// fails to leave the file as it was; concurrent updates are serialized.
    pub fn update_folders<T>(
        &self,
        project: &ProjectId,
        change: impl FnOnce(&mut Vec<ThreadFolder>) -> Result<T>,
    ) -> Result<(T, Vec<ThreadFolder>)> {
        let _guard = self.folders_lock.lock().expect("folders lock");
        let mut folders = self.folders(project);
        let out = change(&mut folders)?;
        let path = self.folders_path(project);
        fs::create_dir_all(path.parent().expect("folders path has a parent"))?;
        write_json(&path, &folders)?;
        Ok((out, folders))
    }

    fn folders_path(&self, project: &ProjectId) -> PathBuf {
        self.root
            .join("projects")
            .join(project)
            .join("folders.json")
    }

    pub fn artifacts_dir(&self, thread: &AgentId) -> PathBuf {
        self.thread_dir(thread).join("artifacts")
    }

    /// Where the thread keeps copies of files as conversations about them found them.
    pub fn focus_dir(&self, thread: &AgentId) -> PathBuf {
        self.thread_dir(thread).join("focus")
    }

    /// Where the output of the thread's processes is logged.
    pub fn process_logs_dir(&self, thread: &AgentId) -> PathBuf {
        self.thread_dir(thread).join("processes")
    }

    /// Copy one thread's artifacts to another (used when forking).
    pub fn copy_artifacts(&self, from: &AgentId, to: &AgentId) -> Result<()> {
        copy_dir(&self.artifacts_dir(from), &self.artifacts_dir(to))
    }

    pub fn projects(&self) -> Vec<Project> {
        read_json(&self.root.join("projects.json")).unwrap_or_default()
    }

    /// Callers serialize read-modify-write themselves (the engine saves while
    /// holding its projects lock).
    pub fn save_projects(&self, projects: &[Project]) -> Result<()> {
        write_json(&self.root.join("projects.json"), &projects)
    }

    pub fn rules(&self, project: &ProjectId) -> ProjectRules {
        read_json(&self.rules_path(project)).unwrap_or_default()
    }

    /// Change a project's rules in place; `change` returns whether anything
    /// changed. Concurrent updates are serialized, so none is lost.
    pub fn update_rules(
        &self,
        project: &ProjectId,
        change: impl FnOnce(&mut ProjectRules) -> bool,
    ) -> Result<()> {
        let _guard = self.rules_lock.lock().expect("rules lock");
        let mut rules = self.rules(project);
        if change(&mut rules) {
            write_json(&self.rules_path(project), &rules)?;
        }
        Ok(())
    }

    fn rules_path(&self, project: &ProjectId) -> PathBuf {
        self.root.join("rules").join(format!("{project}.json"))
    }

    fn thread_dir(&self, thread: &AgentId) -> PathBuf {
        self.root.join("threads").join(thread)
    }

    pub fn save_thread(&self, record: &ThreadRecord) -> Result<()> {
        let dir = self.thread_dir(&record.info.id);
        fs::create_dir_all(&dir)?;
        write_json(&dir.join("thread.json"), record)
    }

    pub fn save_subagent(&self, record: &SubagentRecord) -> Result<()> {
        let dir = self.thread_dir(&record.info.root_id).join("subagents");
        fs::create_dir_all(&dir)?;
        write_json(&dir.join(format!("{}.json", record.info.id)), record)
    }

    pub fn subagent(&self, thread: &AgentId, id: &str) -> Option<SubagentRecord> {
        // Ids come from the model: only plain ids, never paths.
        if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return None;
        }
        read_json(
            &self
                .thread_dir(thread)
                .join("subagents")
                .join(format!("{id}.json")),
        )
    }

    /// A thread's subagents, oldest first.
    pub fn subagents(&self, thread: &AgentId) -> Vec<SubagentRecord> {
        let Ok(entries) = fs::read_dir(self.thread_dir(thread).join("subagents")) else {
            return Vec::new();
        };
        let mut records: Vec<SubagentRecord> = entries
            .filter_map(Result::ok)
            .filter_map(|e| read_json(&e.path()))
            .collect();
        records.sort_by_key(|r| r.info.created_at);
        records
    }

    /// Delete everything stored for a thread: its log, history, artifacts and subagents.
    pub fn delete_thread(&self, thread: &AgentId) -> Result<()> {
        {
            // Under the log lock, so no event for it can be mid-write.
            let mut logs = self.logs.lock().expect("log lock");
            logs.remove(thread);
            self.deleted
                .lock()
                .expect("deleted lock")
                .insert(thread.clone());
        }
        let dir = self.thread_dir(thread);
        // A writer that started just before (a process's log flushing as it's
        // killed) can add a file mid-removal; try again briefly.
        for attempt in 0.. {
            match fs::remove_dir_all(&dir) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(_) if attempt < 5 => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(e) => return Err(e.into()),
            }
        }
        unreachable!()
    }

    pub fn threads(&self) -> Vec<ThreadRecord> {
        let Ok(entries) = fs::read_dir(self.root.join("threads")) else {
            return Vec::new();
        };
        let mut threads: Vec<ThreadRecord> = entries
            .filter_map(Result::ok)
            .filter_map(|e| read_json(&e.path().join("thread.json")))
            .collect();
        threads.sort_by_key(|t| t.info.created_at);
        threads
    }

    /// Append to a thread's log. Streaming deltas stay buffered until the next
    /// structural event, so token-by-token output doesn't mean a write each.
    pub fn append_event(&self, thread: &AgentId, envelope: &Envelope) -> Result<()> {
        let mut logs = self.logs.lock().expect("log lock");
        if self.deleted.lock().expect("deleted lock").contains(thread) {
            return Ok(());
        }
        if !logs.contains_key(thread) {
            let dir = self.thread_dir(thread);
            fs::create_dir_all(&dir)?;
            logs.insert(
                thread.clone(),
                BufWriter::new(open_log(&dir.join("events.jsonl"))?),
            );
        }
        let log = logs.get_mut(thread).expect("log was just inserted");
        serde_json::to_writer(&mut *log, envelope)?;
        log.write_all(b"\n")?;
        if !is_delta(&envelope.event) {
            log.flush()?;
        }
        Ok(())
    }

    pub fn flush(&self) {
        for log in self.logs.lock().expect("log lock").values_mut() {
            let _ = log.flush();
        }
    }

    /// Every recorded event across all threads, in order. Lines that can't be
    /// read (a write torn by a crash) are skipped; the rest of the log still loads.
    pub fn events(&self) -> EventHistory {
        let Ok(entries) = fs::read_dir(self.root.join("threads")) else {
            return EventHistory::default();
        };
        let mut events: Vec<Envelope> = entries
            .filter_map(Result::ok)
            .flat_map(|e| read_log(&e.path().join("events.jsonl")))
            .collect();
        events.sort_by_key(|e| e.seq);
        events.into_iter().collect()
    }
}

/// Open a log for appending. If it ends mid-line (a crash tore the last
/// write), start on a fresh line so the next event isn't glued onto the fragment.
fn open_log(path: &Path) -> Result<File> {
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)?;
    if ends_mid_line(&mut file)? {
        file.write_all(b"\n")?;
    }
    Ok(file)
}

fn ends_mid_line(file: &mut File) -> Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0u8];
    file.read_exact(&mut last)?;
    Ok(last[0] != b'\n')
}

fn read_log(path: &Path) -> Vec<Envelope> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let mut skipped = 0;
    let events = BufReader::new(file)
        .split(b'\n')
        .map_while(Result::ok)
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            let parsed = serde_json::from_slice(&line).ok();
            skipped += usize::from(parsed.is_none());
            parsed
        })
        .collect();
    if skipped > 0 {
        tracing::warn!("skipped {skipped} unreadable lines in {}", path.display());
    }
    events
}

fn is_delta(event: &AgentEvent) -> bool {
    matches!(
        event,
        AgentEvent::TextDelta { .. } | AgentEvent::ThinkingDelta { .. }
    )
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    let Ok(entries) = fs::read_dir(from) else {
        return Ok(());
    };
    fs::create_dir_all(to)?;
    for entry in entries.filter_map(Result::ok) {
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text) {
        Ok(value) => Some(value),
        Err(e) => {
            tracing::warn!("ignoring unreadable {}: {e}", path.display());
            None
        }
    }
}

fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value)?, DEFAULT_MODE)
}

/// Unix permission bits for new files (before the umask).
const DEFAULT_MODE: u32 = 0o666;
const OWNER_ONLY: u32 = 0o600;

/// Write via a uniquely named temp file that is synced and then renamed, so a
/// crash never leaves half a file and concurrent writers never share a temp file.
fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let name = path.file_name().context("no file name")?.to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let written = write_synced(&tmp, bytes, mode).and_then(|()| Ok(fs::rename(&tmp, path)?));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written.with_context(|| format!("cannot write {}", path.display()))
}

fn write_synced(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::AgentEvent;

    fn envelope(seq: u64, agent: &str, event: AgentEvent) -> Envelope {
        Envelope {
            seq,
            agent_id: agent.into(),
            at: 0,
            event,
        }
    }

    #[test]
    fn events_round_trip_in_seq_order() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let notice = |m: &str| AgentEvent::Notice { message: m.into() };
        store
            .append_event(&"t2".to_string(), &envelope(2, "t2", notice("second")))
            .unwrap();
        store
            .append_event(&"t1".to_string(), &envelope(1, "t1", notice("first")))
            .unwrap();
        let history = store.events();
        let seqs: Vec<u64> = history.events().iter().map(|e| e.seq).collect();
        assert_eq!(seqs, vec![1, 2]);
    }

    #[test]
    fn a_torn_log_keeps_its_other_events() {
        let dir = tempfile::tempdir().unwrap();
        let notice = |m: &str| AgentEvent::Notice { message: m.into() };
        let line = |seq| serde_json::to_string(&envelope(seq, "t", notice("ok"))).unwrap();
        let thread_dir = dir.path().join("threads").join("t");
        fs::create_dir_all(&thread_dir).unwrap();
        // A line torn inside a multi-byte character, then a good line, then a
        // last line cut off without its newline.
        let mut log = format!("{}\n", line(1)).into_bytes();
        log.extend_from_slice(b"{\"seq\":2,\"message\":\"\xC3\n");
        log.extend_from_slice(format!("{}\n", line(3)).as_bytes());
        log.extend_from_slice(&line(4).as_bytes()[..20]);
        fs::write(thread_dir.join("events.jsonl"), log).unwrap();

        let store = Store::open(dir.path().to_path_buf()).unwrap();
        store
            .append_event(&"t".to_string(), &envelope(5, "t", notice("after restart")))
            .unwrap();
        let seqs: Vec<u64> = store.events().events().iter().map(|e| e.seq).collect();
        assert_eq!(seqs, vec![1, 3, 5]);
    }

    #[test]
    fn concurrent_saves_never_collide() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..25 {
                        store.save_projects(&[]).unwrap();
                    }
                });
            }
        });
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn concurrent_rule_updates_are_all_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let project = "p".to_string();
        std::thread::scope(|scope| {
            for i in 0..16 {
                let (store, project) = (&store, &project);
                scope.spawn(move || {
                    store
                        .update_rules(project, |rules| {
                            rules.commands.push(format!("cmd{i} *"));
                            true
                        })
                        .unwrap();
                });
            }
        });
        assert_eq!(store.rules(&project).commands.len(), 16);
    }

    #[cfg(unix)]
    #[test]
    fn config_is_created_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let mut config = Config::default();
        config.api_keys.insert("openai".into(), "k".into());
        store.save_config(&config).unwrap();
        let mode = fs::metadata(dir.path().join("config.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(store.config().api_keys["openai"], "k");
    }

    #[cfg(unix)]
    #[test]
    fn moves_the_legacy_key_to_anthropic() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, r#"{"apiKey": "sk-ant-old"}"#).unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        assert_eq!(store.config().api_keys["anthropic"], "sk-ant-old");
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("apiKey\"") && text.contains("sk-ant-old"));
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(store.config().api_keys.len(), 1);
    }
}
