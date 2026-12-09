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
//! projects/<project>/memory.md   the user's private memory for the project
//! projects/<project>/extensions.json the project's extension overrides
//! projects/<project>/folders.json  folders grouping its threads in the sidebar
//! projects/<project>/schedules.json its recurring schedules
//! install-id                     a random UUID, made on the first marketplace rating
//! threads/<thread>/events.jsonl  every event of the thread and its subagents
//! threads/<thread>/thread.json   conversation history needed to resume
//! threads/<thread>/artifacts/    session artifacts (never committed)
//! threads/<thread>/subagents/    each subagent's conversation, so it can be resumed
//! worktrees/…                    git worktrees, one per thread
//! ```
//!
//! The folder is owner-only (0700): it holds keys, histories and logs.

mod config;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::Duration;

use anyhow::{Context, Result};
pub(crate) use muon_io::fs::{OWNER_ONLY, write_atomic};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

pub use self::config::Config;
use self::config::ConfigFile;
use crate::history::EventHistory;
use crate::managed::{self, Managed};
use crate::permissions::ProjectRules;
use crate::preferences::{self, Additions, Loaded, keys};
use crate::protocol::{
    AgentEvent, AgentId, AgentInfo, AgentStatus, Envelope, Project, ProjectContext, ProjectId,
    RecurringSchedule, ThreadFolder,
};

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
    /// What a scheduled thread waits for (docs/scheduled-threads.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<crate::protocol::Schedule>,
    /// Reminders its agent set that haven't fired (docs/scheduled-threads.md §8).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<crate::protocol::Reminder>,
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
    config: ConfigFile,
    logs: Mutex<HashMap<AgentId, BufWriter<File>>>,
    /// Held across read-modify-write of rules files, so concurrent
    /// "Always allow" answers don't overwrite each other.
    rules_lock: Mutex<()>,
    /// The same for folders files.
    folders_lock: Mutex<()>,
    /// The same for recurring schedules files.
    recurring_lock: Mutex<()>,
    /// Threads deleted this session. Late writes (a turn's last save, a
    /// process's final record, a delta still in flight) must not bring their
    /// folder back. Saves hold it for reading while they write, so a delete
    /// waits for a save in progress and every later save sees the tombstone.
    deleted: RwLock<HashSet<AgentId>>,
    /// Thread saves, which run on more than one task (see [`ThreadSave`]).
    thread_saves: ThreadSaves,
    /// The organization's managed settings, read once at open.
    managed: Managed,
}

/// A thread's record taken for saving, with the order it was taken in.
pub struct ThreadSave {
    record: ThreadRecord,
    revision: u64,
}

/// Saves of a thread may be written from several tasks (a step's in the
/// background, the turn end's right away), so they can finish out of order.
/// Each carries the revision it was taken at, and one older than what a
/// thread's file already holds is skipped rather than written over it.
#[derive(Default)]
struct ThreadSaves {
    /// Counts across every thread, so a thread brought back by a new agent
    /// (a Done thread reopened) still saves newer revisions than before.
    taken: AtomicU64,
    /// Per thread, the newest revision written, held while one is written.
    written: Mutex<HashMap<AgentId, Arc<Mutex<u64>>>>,
    /// Saves started in the background and not yet written.
    in_background: Mutex<usize>,
    written_all: Condvar,
}

/// How long quitting waits for saves under way.
const SAVES_AT_QUIT: Duration = Duration::from_secs(5);

impl Store {
    pub fn open(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(root.join("threads"))
            .with_context(|| format!("cannot create {}", root.display()))?;
        fs::create_dir_all(root.join("rules"))?;
        restrict_to_owner(&root)?;
        // Tests keep theirs in the data folder, never the machine's.
        #[cfg(not(test))]
        let (managed_file, owner) = managed::location();
        #[cfg(test)]
        let (managed_file, owner) = (root.join("managed.json"), managed::Owner::RootOrCurrentUser);
        let store = Self {
            managed: managed::read(&managed_file, owner),
            config: ConfigFile::new(root.join("config.json")),
            root,
            logs: Mutex::new(HashMap::new()),
            deleted: RwLock::default(),
            thread_saves: ThreadSaves::default(),
            rules_lock: Mutex::new(()),
            folders_lock: Mutex::new(()),
            recurring_lock: Mutex::new(()),
        };
        store.forget_saved_high_effort();
        Ok(store)
    }

    /// Once per data folder: onboarding used to save the effort it showed
    /// ("high") for everyone, which can't be told from a choice. Effort now
    /// follows each model's own default, so that saved "high" goes back to it;
    /// a "high" chosen after this stays. A marker file records that it ran.
    fn forget_saved_high_effort(&self) {
        let marker = self.root.join(".effort-default-reset");
        if marker.exists() {
            return;
        }
        let text = self.settings_text();
        let saved_high = preferences::parse_object(&text)
            .ok()
            .and_then(|file| file.get(keys::DEFAULT_EFFORT).cloned())
            .is_some_and(|value| value == "high");
        if saved_high {
            match preferences::with_setting(
                &text,
                keys::DEFAULT_EFFORT,
                None,
                &Additions::default(),
            ) {
                Ok(updated) => {
                    if let Err(e) = self.save_settings_text(&updated) {
                        tracing::warn!("couldn't reset the saved default effort: {e:#}");
                        return;
                    }
                }
                Err(e) => {
                    tracing::warn!("couldn't reset the saved default effort: {e}");
                    return;
                }
            }
        }
        if let Err(e) = fs::write(&marker, b"") {
            tracing::warn!("couldn't record the effort reset: {e}");
        }
    }

    /// What the organization's managed.json sets.
    pub fn managed(&self) -> &Managed {
        &self.managed
    }

    /// Effective settings: settings.json under the managed settings.
    pub fn load_prefs(&self, additions: &Additions) -> Loaded {
        preferences::load_managed(&self.settings_text(), additions, &self.managed)
    }

    pub fn default_root() -> PathBuf {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".muon")
    }

    pub fn worktrees_dir(&self) -> PathBuf {
        self.root.join("worktrees")
    }

    /// The saved keys; none while config.json is unreadable (see `config_problem`).
    pub fn config(&self) -> Config {
        self.config.read()
    }

    /// Change the saved keys under the config lock. Refused while
    /// config.json is unreadable, so a bad file never loses its keys.
    pub fn update_config<T>(&self, change: impl FnOnce(&mut Config) -> T) -> Result<T> {
        self.config.update(change)
    }

    /// Why keys can't be read or saved, if they can't.
    pub fn config_problem(&self) -> Option<String> {
        self.config.problem()
    }

    pub fn providers_dir(&self) -> PathBuf {
        self.root.join("providers")
    }

    /// Installed extensions and their state.json.
    pub fn extensions_dir(&self) -> PathBuf {
        self.root.join("extensions")
    }

    /// This install's random id, once something needed one. Only
    /// marketplace ratings send it, so a source can replace a re-rating
    /// instead of counting it twice; it says nothing about who the user is.
    pub fn install_id(&self) -> Option<String> {
        let text = fs::read_to_string(self.root.join(INSTALL_ID)).ok()?;
        let id = text.trim();
        uuid::Uuid::parse_str(id).is_ok().then(|| id.to_owned())
    }

    /// [`Self::install_id`], made now (a random v4 UUID) if there's none yet.
    pub fn ensure_install_id(&self) -> Result<String> {
        if let Some(id) = self.install_id() {
            return Ok(id);
        }
        let id = uuid::Uuid::new_v4().to_string();
        write_atomic(&self.root.join(INSTALL_ID), id.as_bytes(), DEFAULT_MODE)?;
        Ok(id)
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

    /// External agents' cards as last read, with their icons (docs/external-agents.md §10).
    pub fn agent_cards_dir(&self) -> PathBuf {
        self.root.join("cache").join("agent-cards")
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

    /// The user's private memory file for `project`, as written; empty when there's none.
    pub fn private_memory(&self, project: &ProjectId) -> String {
        fs::read_to_string(self.private_memory_path(project)).unwrap_or_default()
    }

    pub fn save_private_memory(&self, project: &ProjectId, text: &str) -> Result<()> {
        let path = self.private_memory_path(project);
        fs::create_dir_all(path.parent().expect("memory path has a parent"))?;
        write_atomic(&path, text.as_bytes(), DEFAULT_MODE)
    }

    fn private_memory_path(&self, project: &ProjectId) -> PathBuf {
        self.root.join("projects").join(project).join("memory.md")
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

    /// A project's recurring schedules, in the order they were made.
    pub fn recurring(&self, project: &ProjectId) -> Vec<RecurringSchedule> {
        read_json(&self.recurring_path(project)).unwrap_or_default()
    }

    /// Change a project's recurring schedules in place and return the
    /// result. `change` fails to leave the file as it was; concurrent
    /// updates are serialized.
    pub fn update_recurring<T>(
        &self,
        project: &ProjectId,
        change: impl FnOnce(&mut Vec<RecurringSchedule>) -> Result<T>,
    ) -> Result<(T, Vec<RecurringSchedule>)> {
        let _guard = self.recurring_lock.lock().expect("recurring lock");
        let mut schedules = self.recurring(project);
        let out = change(&mut schedules)?;
        let path = self.recurring_path(project);
        fs::create_dir_all(path.parent().expect("schedules path has a parent"))?;
        write_json(&path, &schedules)?;
        Ok((out, schedules))
    }

    fn recurring_path(&self, project: &ProjectId) -> PathBuf {
        self.root
            .join("projects")
            .join(project)
            .join("schedules.json")
    }

    pub fn artifacts_dir(&self, thread: &AgentId) -> PathBuf {
        self.thread_path(thread).join("artifacts")
    }

    /// Where the thread keeps copies of files as conversations about them found them.
    pub fn focus_dir(&self, thread: &AgentId) -> PathBuf {
        self.thread_path(thread).join("focus")
    }

    /// Where the output of the thread's processes is logged.
    pub fn process_logs_dir(&self, thread: &AgentId) -> PathBuf {
        self.thread_path(thread).join("processes")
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

    /// Where a thread's files live. The id becomes a path component, so an
    /// id that isn't plain (a runner can send any string) is refused rather
    /// than allowed to name a folder outside `threads/`.
    fn thread_dir(&self, thread: &AgentId) -> Result<PathBuf> {
        if !is_plain_id(thread) {
            anyhow::bail!("Unexpected thread id {thread:?}");
        }
        Ok(self.thread_path(thread))
    }

    /// [`Self::thread_dir`] unchecked, for the folders the engine asks for
    /// by its own threads' ids.
    fn thread_path(&self, thread: &AgentId) -> PathBuf {
        self.root.join("threads").join(thread)
    }

    /// Save a thread, unless it was deleted.
    /// Take `record` to save, as the thread is now. Take it while the
    /// thread's conversation is locked, so revisions follow its changes.
    pub fn thread_save(&self, record: ThreadRecord) -> ThreadSave {
        let revision = self.thread_saves.taken.fetch_add(1, Ordering::SeqCst) + 1;
        ThreadSave { record, revision }
    }

    /// [`Self::save_thread`] on a blocking thread, so the caller doesn't
    /// wait for the disk. [`Self::wait_for_saves`] waits for it.
    pub fn save_thread_in_background(self: &Arc<Self>, save: ThreadSave) {
        *self.thread_saves.in_background.lock().expect("saves lock") += 1;
        let store = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            if let Err(e) = store.save_thread(&save) {
                tracing::error!("failed to save thread: {e:#}");
            }
            let mut pending = store.thread_saves.in_background.lock().expect("saves lock");
            *pending -= 1;
            store.thread_saves.written_all.notify_all();
        });
    }

    /// Wait (a while, at most) for the saves started in the background to
    /// be written: called at quit, so quitting mid-turn loses no step.
    pub fn wait_for_saves(&self) {
        let pending = self.thread_saves.in_background.lock().expect("saves lock");
        let _ =
            self.thread_saves
                .written_all
                .wait_timeout_while(pending, SAVES_AT_QUIT, |pending| *pending > 0);
    }

    /// Write a thread's record, unless a newer one was written already.
    pub fn save_thread(&self, save: &ThreadSave) -> Result<()> {
        let ThreadSave { record, revision } = save;
        let deleted = self.deleted.read().expect("deleted lock");
        if deleted.contains(&record.info.id) {
            return Ok(());
        }
        let written = self
            .thread_saves
            .written
            .lock()
            .expect("thread saves lock")
            .entry(record.info.id.clone())
            .or_default()
            .clone();
        let mut written = written.lock().expect("thread save lock");
        if *written >= *revision {
            return Ok(());
        }
        let dir = self.thread_dir(&record.info.id)?;
        fs::create_dir_all(&dir)?;
        write_json(&dir.join("thread.json"), record)?;
        *written = *revision;
        Ok(())
    }

    /// Save a subagent, unless its thread was deleted.
    pub fn save_subagent(&self, record: &SubagentRecord) -> Result<()> {
        let deleted = self.deleted.read().expect("deleted lock");
        if deleted.contains(&record.info.root_id) {
            return Ok(());
        }
        if !is_plain_id(&record.info.id) {
            anyhow::bail!("Unexpected subagent id {:?}", record.info.id);
        }
        let dir = self.thread_dir(&record.info.root_id)?.join("subagents");
        fs::create_dir_all(&dir)?;
        write_json(&dir.join(format!("{}.json", record.info.id)), record)
    }

    pub fn subagent(&self, thread: &AgentId, id: &str) -> Option<SubagentRecord> {
        // Ids come from the model: only plain ids, never paths.
        if !is_plain_id(id) {
            return None;
        }
        read_json(
            &self
                .thread_dir(thread)
                .ok()?
                .join("subagents")
                .join(format!("{id}.json")),
        )
    }

    /// A thread's subagents, oldest first.
    pub fn subagents(&self, thread: &AgentId) -> Vec<SubagentRecord> {
        let Ok(dir) = self.thread_dir(thread) else {
            return Vec::new();
        };
        let Ok(entries) = fs::read_dir(dir.join("subagents")) else {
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
        let dir = self.thread_dir(thread)?;
        {
            // Under the log lock, so no event for it can be mid-write.
            let mut logs = self.logs.lock().expect("log lock");
            logs.remove(thread);
            self.deleted
                .write()
                .expect("deleted lock")
                .insert(thread.clone());
        }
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
        if self.deleted.read().expect("deleted lock").contains(thread) {
            return Ok(());
        }
        if !logs.contains_key(thread) {
            let dir = self.thread_dir(thread)?;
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

    /// Remember that Muon is quitting normally, so the next launch can tell
    /// a quit from a crash (see [`Self::take_clean_exit`]).
    pub fn mark_clean_exit(&self) {
        if let Err(e) = fs::write(self.root.join(CLEAN_EXIT), "") {
            tracing::warn!("couldn't record a clean exit: {e}");
        }
    }

    /// Whether the last session ended with [`Self::mark_clean_exit`]. Clears
    /// the mark, so a crash in this session doesn't look like a quit.
    pub fn take_clean_exit(&self) -> bool {
        fs::remove_file(self.root.join(CLEAN_EXIT)).is_ok()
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
/// Whether `id` has the shape of the ids the engine makes (`t_3f2a…`,
/// `a_…`, `perm_…`): ASCII letters, digits and `_`, at most 64 of them. Ids
/// become file and ref names, so anything else (`..`, `/`, an absolute path)
/// that arrives from outside, like a runner's stream, is refused.
pub fn is_plain_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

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

/// This install's random id (see `Store::install_id`).
const INSTALL_ID: &str = "install-id";

/// Present between a normal quit and the next launch.
const CLEAN_EXIT: &str = "clean-exit";

/// Unix permission bits for new files (before the umask).
const DEFAULT_MODE: u32 = 0o666;

/// Make `dir` owner-only (0700), also when an older version created it open.
fn restrict_to_owner(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(dir)?.permissions().mode();
        if mode & 0o077 != 0 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                .with_context(|| format!("cannot restrict {}", dir.display()))?;
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_saved_high_effort_goes_back_to_the_models_default_once() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("settings.json"),
            r#"{ "agent.defaultEffort": "high", "agent.defaultModel": "anthropic:claude-opus-5-5" }"#,
        )
        .unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let file = preferences::parse_object(&store.settings_text()).unwrap();
        assert!(file.get(keys::DEFAULT_EFFORT).is_none());
        assert_eq!(
            file.get(keys::DEFAULT_MODEL).unwrap(),
            "anthropic:claude-opus-5-5"
        );

        // Chosen again afterwards, "high" stays.
        fs::write(
            dir.path().join("settings.json"),
            r#"{ "agent.defaultEffort": "high" }"#,
        )
        .unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let file = preferences::parse_object(&store.settings_text()).unwrap();
        assert_eq!(file.get(keys::DEFAULT_EFFORT).unwrap(), "high");
    }

    #[test]
    fn other_saved_efforts_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("settings.json"),
            r#"{ "agent.defaultEffort": "low" }"#,
        )
        .unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let file = preferences::parse_object(&store.settings_text()).unwrap();
        assert_eq!(file.get(keys::DEFAULT_EFFORT).unwrap(), "low");
    }
    use super::*;
    use crate::protocol::AgentEvent;

    fn envelope(seq: u64, agent: &str, event: AgentEvent) -> Envelope {
        Envelope {
            seq,
            agent_id: agent.into(),
            at: 0,
            by: None,
            loop_owner: None,
            event,
        }
    }

    #[test]
    fn an_older_thread_save_never_replaces_a_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let record = |title: &str| -> ThreadRecord {
            serde_json::from_value(serde_json::json!({
                "info": { "id": "t1", "parentId": null, "rootId": "t1", "projectId": "p1",
                          "kind": "thread", "title": title, "color": 0, "cwd": "/tmp",
                          "options": { "model": "m", "effort": "low", "mode": "autoEdit" },
                          "branch": null, "forkedFrom": null, "createdAt": 0 },
                "baseSha": null, "messages": [], "turnEnds": [], "checkpoints": {}
            }))
            .unwrap()
        };
        // A step's save taken first but written last, as a background write can be.
        let step = store.thread_save(record("after the step"));
        let turn_end = store.thread_save(record("after the turn"));
        store.save_thread(&turn_end).unwrap();
        store.save_thread(&step).unwrap();
        assert_eq!(store.threads()[0].info.title, "after the turn");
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
    fn ids_that_are_paths_reach_nothing_on_disk() {
        let home = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("keep");
        fs::create_dir_all(&victim).unwrap();
        fs::write(victim.join("file.txt"), "mine").unwrap();
        let store = Store::open(home.path().join("muon")).unwrap();
        let notice = AgentEvent::Notice {
            message: "x".into(),
        };
        let escapes = [
            victim.to_string_lossy().into_owned(),
            "../../keep".to_owned(),
            "..".to_owned(),
            "t/../x".to_owned(),
            String::new(),
        ];
        for id in &escapes {
            assert!(store.delete_thread(id).is_err(), "{id}");
            assert!(
                store
                    .append_event(id, &envelope(1, id, notice.clone()))
                    .is_err(),
                "{id}"
            );
        }
        assert_eq!(fs::read_to_string(victim.join("file.txt")).unwrap(), "mine");
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
        assert!(store.events().events().is_empty());
        assert!(is_plain_id("t_3f2a9c01b2d4"));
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
        store
            .update_config(|config| config.api_keys.insert("openai".into(), "k".into()))
            .unwrap();
        let mode = fs::metadata(dir.path().join("config.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(store.config().api_keys["openai"], "k");
    }

    #[cfg(unix)]
    #[test]
    fn the_folder_is_made_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("muon");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        Store::open(root.clone()).unwrap();
        let mode = fs::metadata(&root).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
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
