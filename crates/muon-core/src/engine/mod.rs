//! The engine: owns every agent and is the only API the UI layer talks to.

mod agent;
mod api_errors;
mod archive;
mod ask;
mod auto_group;
mod code;
mod code_hooks;
mod collapse;
mod commands;
mod context_refresh;
mod delegate;
mod direct_chat;
#[cfg(test)]
mod e2e;
mod elapsed;
mod emitter;
mod focus;
mod git_panel;
mod folders;
mod hook_points;
mod hosting;
mod loop_agent;
mod extension_host;
mod extensions;
mod external;
mod file_watch;
mod managed_extensions;
mod marketplace;
mod mcp;
mod mcp_add;
mod memory;
mod merging;
mod model_profiles;
mod multiplayer;
mod new_project;
mod next_steps;
mod notes;
mod problems;
mod processes;
mod project_context;
mod provider_limits;
mod provider_tools;
mod providers;
mod recovery;
mod runner;
mod runtimes;
mod schedule;
mod scout;
mod settings;
mod share_layout;
mod short_answer;
mod skills;
mod suggest_layout;
mod tasks;
mod teams;
mod titles;
pub mod turns;
mod widgets;

pub use emitter::EventSink;
pub(crate) use hosting::as_actor;
pub use hosting::HostedThread;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::{Context, Result, anyhow, bail};
use muon_harness::{compaction, routing, task_list};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use self::agent::{Agent, Conversation, Inbound, NextTurn, UserMessage};
pub(crate) use self::emitter::Emitter;
use self::turns::{TurnCommand, TurnHost, TurnLink, TurnOffer};
use crate::chamber::{ChamberError, Roster, RosterChange};
use crate::history::EventHistory;
use crate::mcp::McpManager;
use crate::pending::Pending;
use crate::permissions::PermissionBroker;
use crate::preferences::{Prefs, keys};
use crate::processes::Processes;
use crate::prompt::{self, PromptInputs, Role};
use crate::protocol::{
    AgentEvent, AgentId, AgentInfo, AgentKind, AgentOptions, AgentStatus, AttachmentUpload,
    Envelope, ForkOrigin, MemberId, MessageMode, Millis, PermissionDecision, Project, ProjectId,
    ProjectPolicy, QuestionAnswer, Snapshot, now_ms,
};
use crate::provider::Registry;
use crate::skills::SkillBook;
use crate::store::{Store, SubagentRecord, ThreadSave};
use crate::tools::{Roots, ToolSet};
use crate::{attachments, git};

/// Number of colors in the UI's agent palette.
const PALETTE_SIZE: u8 = 8;

pub(crate) struct Inner {
    store: Arc<Store>,
    emitter: Arc<Emitter>,
    /// Every shell command agents ran this session, and the ones still running.
    processes: Processes,
    broker: PermissionBroker,
    /// Shared projects: who's in them, their policy, and whose turns run.
    shared: multiplayer::Shared,
    /// Notes waiting for an agent's next step, e.g. that the user talked to one of its subagents.
    notes: notes::Notes,
    /// Questions agents asked with `ask_user`; `None` answers mean the user skipped.
    questions: Pending<Option<Vec<QuestionAnswer>>>,
    /// Widgets agents showed with `show_widget`, and those waiting for a submit.
    widgets: widgets::Widgets,
    /// Every agent's task list (the `tasks` tool).
    tasks: tasks::TaskLists,
    /// Model providers; replaced whole when keys, files or model lists change.
    providers: RwLock<Arc<Registry>>,
    /// Commands that print providers' keys, with the keys they printed.
    key_commands: crate::key_commands::KeyCommands,
    /// What providers last said about their rate limits and credit.
    provider_limits: provider_limits::LimitsStore,
    /// Installed extensions and what outlives each reload of them.
    extensions: extensions::ExtensionRuntime,
    /// Marketplace sources' cached indexes and pending install plans.
    marketplaces: crate::extensions::marketplace::Marketplaces,
    /// For background work started from synchronous calls.
    runtime: tokio::runtime::Handle,
    agents: Mutex<HashMap<AgentId, Arc<Agent>>>,
    projects: Mutex<Vec<Project>>,
    next_color: AtomicU8,
    /// Projects created from a prompt whose context gets rebuilt once their first turn ends.
    seed_context_after_first_turn: Mutex<HashSet<ProjectId>>,
    /// Keeping context documents current after major changes.
    context_refresh: context_refresh::ContextRefresh,
    /// MCP clients, shared by every thread of a project.
    mcp: McpManager,
    /// What code extensions' host calls share, like the storage lock.
    extension_host: extension_host::HostState,
    /// Code hook registrations and calls, and which threads ran `SessionStart`.
    hooks: hook_points::HookState,
    /// External agents' endpoints, and stopping their replies.
    external: external::ExternalRuntime,
    /// Programs Muon downloads for extensions that need them (uv).
    runtimes: runtimes::RuntimeState,
    /// Scheduled threads waiting to start, and agents' proposals for them.
    schedules: schedule::Scheduler,
    /// Agents' `add_mcp_server` proposals waiting for the user.
    mcp_proposals: mcp_add::Proposals,
    /// The project memory Muon last saw, to tell threads what changed.
    memory: memory::MemoryState,
    /// How often skills changed, so running agents get theirs again.
    skills: skills::SkillState,
    /// Shared projects' turns that people's Muons run (`turns::serve`, `turns::remote`).
    turns: turns::Turns,
    /// Each thread's branch against the project's, as last told, and where checkouts were.
    merges: merging::MergeWatch,
    /// The folders the UI shows, watched for changes on disk.
    file_watches: file_watch::FileWatches,
}

/// A new thread's first message, and who it goes to when it mentions
/// external agents (see `external::Routing`).
struct FirstMessage {
    message: UserMessage,
    routing: Option<external::Routing>,
    /// The file the thread is about, if it was started from one (see `focus`).
    focus: Option<String>,
}

impl From<UserMessage> for FirstMessage {
    fn from(message: UserMessage) -> Self {
        Self {
            message,
            routing: None,
            focus: None,
        }
    }
}

/// Where a thread works.
struct Workspace {
    cwd: PathBuf,
    branch: Option<String>,
    base_sha: Option<String>,
    /// Why it works in the project folder rather than a worktree of its own, if it does.
    in_place: Option<InPlace>,
}

/// Why a thread works in the project folder itself: no branch, checkpoints or forks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InPlace {
    NotGit,
    NoCommits,
    WorktreesOff,
}

impl InPlace {
    /// What the thread says about it when it starts, with the way out.
    fn notice(self) -> &'static str {
        match self {
            Self::NotGit => "Not a git repository: no branches, checkpoints or forks.",
            Self::NoCommits => {
                "No commits yet, so this thread works in the project folder without checkpoints \
                 or forks. Make a first commit to enable them."
            }
            Self::WorktreesOff => "Worktrees are off in Settings.",
        }
    }
}

/// A new thread: its project, first message and how it runs. See [`Engine::create_thread`].
pub struct NewThread {
    pub project_id: ProjectId,
    pub prompt: String,
    pub options: AgentOptions,
    /// Files attached to the first message.
    pub attachments: Vec<AttachmentUpload>,
    /// External agents the first message mentions that the user agreed to
    /// share the thread with (docs/external-agents.md §3).
    pub share_with: Vec<String>,
    /// A file the conversation is about: the thread is named after it and
    /// its first message names it.
    pub focus_file: Option<String>,
}

impl NewThread {
    pub fn new(project_id: &str, prompt: &str, options: AgentOptions) -> Self {
        Self {
            project_id: project_id.to_owned(),
            prompt: prompt.to_owned(),
            options,
            attachments: Vec::new(),
            share_with: Vec::new(),
            focus_file: None,
        }
    }
}

/// A message from the user to an agent. See [`Engine::send_message`].
pub struct NewMessage {
    pub text: String,
    /// What happens while the agent works: delivered at its next step, or after this turn.
    pub mode: MessageMode,
    /// Files attached to it; threads only.
    pub attachments: Vec<AttachmentUpload>,
    /// External agents it mentions that the user just agreed to share the
    /// thread with (docs/external-agents.md §4).
    pub share_with: Vec<String>,
    /// A file that's the subject of the thread's conversation from here on.
    pub focus_file: Option<String>,
}

impl NewMessage {
    pub fn new(text: &str, mode: MessageMode) -> Self {
        Self {
            text: text.to_owned(),
            mode,
            attachments: Vec::new(),
            share_with: Vec::new(),
            focus_file: None,
        }
    }
}

impl Inner {
    fn next_color(&self) -> u8 {
        self.next_color.fetch_add(1, Ordering::Relaxed) % PALETTE_SIZE
    }

    fn agent(&self, id: &str) -> Result<Arc<Agent>> {
        self.agents
            .lock()
            .expect("agents lock")
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow!("No agent {id}"))
    }

    /// How many subagent levels `agent` is below its thread (0 for a thread).
    fn subagent_depth(&self, agent: &Agent) -> usize {
        if agent.info.kind != AgentKind::Subagent {
            return 0;
        }
        let agents = self.agents.lock().expect("agents lock");
        let mut depth = 1;
        let mut parent = agent
            .info
            .parent_id
            .as_deref()
            .and_then(|id| agents.get(id));
        while let Some(ancestor) = parent.filter(|a| a.info.kind == AgentKind::Subagent) {
            depth += 1;
            parent = ancestor
                .info
                .parent_id
                .as_deref()
                .and_then(|id| agents.get(id));
        }
        depth
    }

    /// The thread an agent belongs to; code queries always work on the thread's
    /// worktree. Finished subagents are no longer registered, so they are
    /// resolved through their `Spawned` event.
    fn thread_of(&self, id: &str) -> Result<Arc<Agent>> {
        let root = match self.agent(id) {
            Ok(agent) => agent.info.root_id.clone(),
            Err(e) => self.emitter.root_of(id).ok_or(e)?,
        };
        self.agent(&root)
    }

    fn project(&self, id: &str) -> Result<Project> {
        let projects = self.projects.lock().expect("projects lock");
        projects
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| anyhow!("No project {id}"))
    }

    /// Add `project` unless a project with its path exists (which is then
    /// returned instead). Saved while the lock is held, so concurrent adds
    /// can't save a stale list over each other.
    fn insert_project(&self, project: Project) -> Result<Project> {
        let mut projects = self.projects.lock().expect("projects lock");
        if let Some(existing) = projects.iter().find(|p| p.path == project.path) {
            return Ok(existing.clone());
        }
        projects.push(project.clone());
        if let Err(e) = self.store.save_projects(&projects) {
            projects.pop();
            return Err(e);
        }
        Ok(project)
    }

    /// Current preferences; read fresh so edits to settings.json apply right away.
    fn prefs(&self) -> Prefs {
        let extensions = self.extensions();
        self.store.load_prefs(extensions.global_additions()).prefs
    }

    fn roots(&self, agent: &Agent) -> Roots {
        Roots {
            cwd: agent.cwd(),
            artifacts: self.store.artifacts_dir(&agent.info.root_id),
        }
    }

    fn register(&self, agent: Arc<Agent>) {
        self.agents
            .lock()
            .expect("agents lock")
            .insert(agent.info.id.clone(), agent);
    }

    /// Forget a finished subagent. Its events stay in the history.
    fn unregister(&self, id: &str) {
        self.agents.lock().expect("agents lock").remove(id);
    }

    /// Create a thread agent and the worker that processes its messages in order.
    fn start_thread(self: &Arc<Self>, info: AgentInfo, conversation: Conversation) -> Arc<Agent> {
        let role = if info.kind == AgentKind::Context {
            Role::Context
        } else {
            Role::Thread
        };
        let cwd = PathBuf::from(&info.cwd);
        let (system_prompt, skills) = self.prompt_for(
            role,
            &cwd,
            info.branch.as_deref(),
            &info.project_id,
            &info.id,
        );
        let tools = if role == Role::Context {
            ToolSet::read_only()
        } else {
            ToolSet::standard(skills)
        };
        let (inbox, mut messages) = mpsc::unbounded_channel::<Inbound>();
        let agent = Arc::new(Agent::new(
            info,
            system_prompt,
            tools,
            conversation,
            CancellationToken::new(),
            Some(inbox),
        ));
        self.register(agent.clone());

        let (inner, worker) = (Arc::clone(self), Arc::clone(&agent));
        let task = tokio::spawn(async move {
            // Ends when the thread is deleted, letting go of it and its conversation.
            while let Some(next) = worker.next_turn(&mut messages).await {
                match next {
                    NextTurn::Message {
                        message,
                        message_id,
                    } => {
                        // In a shared project, a turn whose author is away waits for them.
                        let by = message.by.as_ref();
                        if let Some(author) = turns::remote_author(&inner, &worker, by).await {
                            let queued = message_id.is_some();
                            match turns::wait_for_author(&inner, &worker, &author, queued).await {
                                turns::Gate::Run => {}
                                turns::Gate::Requeue => {
                                    if let Err(e) = worker.queue_message(message, message_id) {
                                        tracing::warn!("couldn't requeue a message: {e:#}");
                                    }
                                    continue;
                                }
                                turns::Gate::Drop => {
                                    if let Some(message_id) = message_id {
                                        let cancelled = AgentEvent::MessageCancelled { message_id };
                                        worker.emit(&inner.emitter, cancelled);
                                    }
                                    continue;
                                }
                            }
                        }
                        if let Some(message_id) = message_id {
                            let delivered = AgentEvent::MessageDelivered { message_id };
                            worker.emit(&inner.emitter, delivered);
                        }
                        runner::run_thread_turn(&inner, &worker, message).await;
                    }
                    NextTurn::Retry => runner::retry_thread_turn(&inner, &worker).await,
                }
            }
        });
        agent.set_worker(task);
        agent
    }

    /// The system prompt for an agent of `role`, and the skills it lists.
    fn prompt_for(
        &self,
        role: Role,
        cwd: &Path,
        branch: Option<&str>,
        project: &ProjectId,
        own_thread: &AgentId,
    ) -> (String, SkillBook) {
        let prefs = self.prefs();
        let builds_context = role == Role::Context;
        let extensions = self.extensions().effective(Some(project));
        let skills = if builds_context {
            SkillBook::default()
        } else {
            self.skill_book(project, cwd)
        };
        let extension_instructions: Vec<(String, String)> = extensions
            .instructions(role.instruction_role())
            .map(|i| (i.extension_id.clone(), i.text.clone()))
            .collect();
        let project_context = (!builds_context && prefs.bool(keys::PROJECT_CONTEXT))
            .then(|| self.store.project_context(project))
            .flatten()
            .map(|c| c.text);
        let other_threads = if builds_context {
            Vec::new()
        } else {
            self.other_threads(project, own_thread)
        };
        let memory = matches!(role, Role::Thread | Role::Subagent)
            .then(|| self.project(project).ok())
            .flatten()
            .map(|p| self.memory_for_agents(&p));
        let prompt = prompt::system_prompt(&PromptInputs {
            role,
            cwd,
            branch,
            skills: &skills.skills(),
            custom_instructions: prefs.str(keys::CUSTOM_INSTRUCTIONS),
            project_context: project_context.as_deref(),
            memory: memory.as_ref(),
            other_threads: &other_threads,
            auto_commit: prefs.bool(keys::AUTO_COMMIT),
            visual: prefs.bool(keys::VISUAL_PROGRESS),
            writing_style: if builds_context {
                ""
            } else {
                extensions.writing_style().unwrap_or_default()
            },
            extension_instructions: &extension_instructions,
            efficient_reads: prefs.bool(keys::EFFICIENT_READS),
        });
        (prompt, skills)
    }

    /// One line per other working thread in the project, newest first.
    fn other_threads(&self, project: &ProjectId, own_thread: &AgentId) -> Vec<String> {
        const MAX_LISTED: usize = 15;
        let agents = self.agents.lock().expect("agents lock");
        let mut threads: Vec<&Arc<Agent>> = agents
            .values()
            .filter(|a| &a.info.project_id == project && &a.info.id != own_thread)
            .filter(|a| matches!(a.info.kind, AgentKind::Thread | AgentKind::Fork))
            .collect();
        threads.sort_by_key(|a| std::cmp::Reverse(a.info.created_at));
        threads
            .into_iter()
            .take(MAX_LISTED)
            .map(|a| match &a.info.branch {
                Some(branch) => format!("{} (`{branch}`)", a.title()),
                None => a.title(),
            })
            .collect()
    }

    fn is_registered(&self, id: &str) -> bool {
        self.agents.lock().expect("agents lock").contains_key(id)
    }

    /// Bring back one of `parent`'s subagents with its saved conversation, to continue it.
    fn resume_subagent(
        &self,
        parent: &Agent,
        id: &str,
        cancel: CancellationToken,
    ) -> std::result::Result<Arc<Agent>, String> {
        if self.is_registered(id) {
            return Err(format!("Subagent {id} is still running."));
        }
        let record = self
            .store
            .subagent(&parent.info.root_id, id)
            .ok_or_else(|| {
                format!("There's no subagent {id} in this thread. `list_subagents` shows yours.")
            })?;
        if record.info.parent_id.as_deref() != Some(parent.info.id.as_str()) {
            return Err(format!("Subagent {id} was started by another agent."));
        }
        Ok(self.revive_subagent(record, cancel))
    }

    /// Register a saved subagent again, with its conversation, ready for its next instruction.
    fn revive_subagent(&self, record: SubagentRecord, cancel: CancellationToken) -> Arc<Agent> {
        let cwd = PathBuf::from(&record.info.cwd);
        let (system_prompt, skills) = self.prompt_for(
            Role::Subagent,
            &cwd,
            record.info.branch.as_deref(),
            &record.info.project_id,
            &record.info.root_id,
        );
        let mut messages = record.messages;
        agent::close_unanswered_tool_calls(&mut messages);
        let conversation = Conversation {
            messages,
            ..Conversation::default()
        };
        let agent = Arc::new(Agent::new(
            record.info,
            system_prompt,
            ToolSet::standard(skills),
            conversation,
            cancel,
            None,
        ));
        self.register(agent.clone());
        agent
    }

    /// Leave a note an agent reads at its next step (see `take_notes`).
    fn leave_note(&self, agent: &AgentId, note: String) {
        self.notes.leave(&self.emitter, agent, note);
    }

    fn take_notes(&self, agent: &Agent) -> Vec<String> {
        self.notes.take(&self.emitter, agent)
    }

    /// What the user sent to `thread`, with the files they attached saved into its artifacts.
    fn user_message(
        &self,
        thread: &AgentId,
        text: &str,
        uploads: &[AttachmentUpload],
    ) -> Result<UserMessage> {
        if text.trim().is_empty() && uploads.is_empty() {
            bail!("The message is empty");
        }
        let attached = attachments::attach(&self.store.artifacts_dir(thread), uploads)?;
        Ok(UserMessage {
            text: text.to_owned(),
            attached,
            ask_first: Vec::new(),
            by: emitter::ACTOR.try_with(Clone::clone).ok(),
        })
    }

    /// Save a subagent's conversation so it can be resumed later.
    async fn save_subagent(&self, agent: &Agent, status: AgentStatus, report: Option<String>) {
        let record = SubagentRecord {
            info: agent.info.clone(),
            messages: agent.conversation.lock().await.messages.clone(),
            status,
            report,
        };
        if let Err(e) = self.store.save_subagent(&record) {
            tracing::error!("failed to save subagent {}: {e:#}", agent.info.id);
        }
    }

    /// Create (and announce) a subagent working for `parent`, running with
    /// `options` (the parent's, or routed to a smaller model).
    fn spawn_subagent(
        &self,
        parent: &Agent,
        title: &str,
        options: AgentOptions,
        cancel: CancellationToken,
    ) -> Arc<Agent> {
        let cwd = parent.cwd();
        let (system_prompt, skills) = self.prompt_for(
            Role::Subagent,
            &cwd,
            parent.info.branch.as_deref(),
            &parent.info.project_id,
            &parent.info.root_id,
        );
        let info = self.subagent_info(parent, title, options);
        let agent = Arc::new(Agent::new(
            info.clone(),
            system_prompt,
            ToolSet::standard(skills),
            Conversation::default(),
            cancel,
            None,
        ));
        self.register(agent.clone());
        agent.emit(&self.emitter, AgentEvent::Spawned { agent: info });
        agent
    }

    /// Who a new subagent of `parent` is: in its tree, worktree and branch.
    fn subagent_info(&self, parent: &Agent, title: &str, options: AgentOptions) -> AgentInfo {
        AgentInfo {
            id: new_id("a"),
            parent_id: Some(parent.info.id.clone()),
            root_id: parent.info.root_id.clone(),
            project_id: parent.info.project_id.clone(),
            kind: AgentKind::Subagent,
            title: title.to_owned(),
            color: self.next_color(),
            options,
            cwd: parent.info.cwd.clone(),
            branch: parent.info.branch.clone(),
            forked_from: None,
            created_at: now_ms(),
            updates_context: false,
            runner: None,
            started_by: None,
        }
    }

    /// A worktree on a fresh branch for a new thread, or the project folder
    /// itself (saying why) when the project isn't a git repository with
    /// commits or worktrees are off.
    async fn prepare_workspace(
        &self,
        project: &Project,
        title: &str,
        id: &str,
        from: Option<&str>,
    ) -> Result<Workspace> {
        let in_place = |reason| -> Result<Workspace> {
            refuse_whole_disk_in_place(Path::new(&project.path))?;
            Ok(Workspace {
                cwd: PathBuf::from(&project.path),
                branch: None,
                base_sha: None,
                in_place: Some(reason),
            })
        };
        if !self.refresh_is_git(project).await {
            return in_place(InPlace::NotGit);
        }
        if !self.prefs().bool(keys::USE_WORKTREES) {
            return in_place(InPlace::WorktreesOff);
        }
        let base = match from {
            Some(sha) => sha.to_owned(),
            None => match git::head(Path::new(&project.path)).await {
                Ok(head) => head,
                Err(_) => return in_place(InPlace::NoCommits),
            },
        };
        let suffix = id_suffix(id);
        let slug = slugify(title);
        let branch = format!("muon/{slug}-{suffix}");
        let cwd = self
            .store
            .worktrees_dir()
            .join(format!(
                "{}-{}",
                slugify(&project.name),
                id_suffix(&project.id)
            ))
            .join(format!("{slug}-{suffix}"));
        git::add_worktree(Path::new(&project.path), &cwd, &branch, &base).await?;
        Ok(Workspace {
            cwd,
            branch: Some(branch),
            base_sha: Some(base),
            in_place: None,
        })
    }

    /// Whether the project is a git repository now: a folder can become one
    /// (or stop being one) after it was added. A change is saved.
    async fn refresh_is_git(&self, project: &Project) -> bool {
        let is_git = git::is_repo(Path::new(&project.path)).await;
        if is_git != project.is_git {
            let mut projects = self.projects.lock().expect("projects lock");
            let mut changed = projects.clone();
            if let Some(stored) = changed.iter_mut().find(|p| p.id == project.id) {
                stored.is_git = is_git;
                match self.store.save_projects(&changed) {
                    Ok(()) => *projects = changed,
                    Err(e) => tracing::warn!("couldn't save the projects: {e:#}"),
                }
            }
        }
        is_git
    }

    /// Hand a user message to a thread: a new turn when it's idle, otherwise
    /// at its next step (`Steer`) or after this turn (`Queue`). Returns the
    /// id it waits under while the agent works.
    fn deliver(
        &self,
        agent: &Agent,
        message: UserMessage,
        mode: MessageMode,
    ) -> Result<Option<String>> {
        if !agent.is_busy() {
            return agent.queue_message(message, None).map(|()| None);
        }
        let message_id = new_id("m");
        let event = AgentEvent::MessageQueued {
            message_id: message_id.clone(),
            text: message.text.clone(),
            mode,
            attachments: message.attached.attachments.clone(),
            mentions: self.mentions(&agent.info.project_id, &message.text),
        };
        multiplayer::as_author(message.by.as_ref(), || agent.emit(&self.emitter, event));
        match mode {
            MessageMode::Steer => agent.steer(message_id.clone(), message),
            MessageMode::Queue => agent.queue_message(message, Some(message_id.clone()))?,
        }
        Ok(Some(message_id))
    }

    async fn save(&self, agent: &Agent) {
        let save = self.take_save(agent).await;
        if let Err(e) = self.store.save_thread(&save) {
            tracing::error!("failed to save thread: {e:#}");
        }
    }

    /// [`Self::save`], with the writing done on another thread: a step's
    /// save goes to disk while its next request is under way, not before.
    async fn save_in_background(&self, agent: &Agent) {
        let save = self.take_save(agent).await;
        self.store.save_thread_in_background(save);
    }

    async fn take_save(&self, agent: &Agent) -> ThreadSave {
        let conversation = agent.conversation.lock().await;
        self.store.thread_save(agent.to_record(&conversation))
    }
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

impl Engine {
    /// Load state from `root` (usually `~/.muon`) and resume every thread.
    /// `bundled_extensions` is the folder of extensions shipped with the app
    /// (its resources' `extensions/`). Must be called inside a Tokio runtime.
    pub fn open(
        root: PathBuf,
        bundled_extensions: PathBuf,
        sink: Arc<dyn EventSink>,
    ) -> Result<Self> {
        let store = Arc::new(Store::open(root)?);
        let registry = extensions::open_registry(&store, &bundled_extensions);
        let key_commands = crate::key_commands::KeyCommands::default();
        let providers =
            providers::load_registry(&store, registry.effective(None).providers(), &key_commands);
        let history = store.events();
        let interrupted = interrupted_agents(&history);
        let quit = store.take_clean_exit();
        let last_activity = last_activity_by_thread(&history);
        let agent_count = history
            .events()
            .iter()
            .filter(|e| matches!(e.event, AgentEvent::Spawned { .. }))
            .count();
        let threads: Vec<(AgentInfo, Conversation)> = store
            .threads()
            .into_iter()
            .map(|record| {
                let (info, mut conversation) = Conversation::restore(record);
                recovery::recover_interrupted_turn(history.events(), &info.id, &mut conversation);
                (info, conversation)
            })
            .collect();

        let (mcp_events, mcp_receiver) = mpsc::unbounded_channel();
        let notes = notes::Notes::from_history(&history);
        let merges = merging::MergeWatch::from_history(&history);
        let schedules = schedule::Scheduler::default();
        let sink = schedules.watch(sink);
        let emitter = Arc::new(Emitter::new(history, store.clone(), sink));
        let inner = Arc::new(Inner {
            processes: Processes::new(Arc::new(processes::Reporter(emitter.clone()))),
            emitter,
            broker: PermissionBroker::new("perm"),
            shared: multiplayer::Shared::default(),
            questions: Pending::new("question"),
            widgets: Default::default(),
            tasks: Default::default(),
            notes,
            providers: RwLock::new(Arc::new(providers)),
            key_commands,
            provider_limits: Default::default(),
            extensions: extensions::ExtensionRuntime::new(registry),
            marketplaces: crate::extensions::marketplace::Marketplaces::new(
                store.extensions_dir().join(".cache").join("marketplaces"),
            ),
            runtime: tokio::runtime::Handle::current(),
            agents: Mutex::new(HashMap::new()),
            projects: Mutex::new(store.projects()),
            next_color: AtomicU8::new((agent_count % PALETTE_SIZE as usize) as u8),
            seed_context_after_first_turn: Mutex::new(HashSet::new()),
            context_refresh: Default::default(),
            mcp: McpManager::new(mcp_events),
            extension_host: Default::default(),
            hooks: hook_points::HookState::new(),
            external: Default::default(),
            runtimes: runtimes::RuntimeState::new(store.runtimes_dir()),
            schedules,
            mcp_proposals: mcp_add::Proposals::default(),
            memory: memory::MemoryState::default(),
            skills: Default::default(),
            turns: turns::Turns::open(&store),
            merges,
            file_watches: Default::default(),
            store,
        });
        inner.hooks.bind(&inner);
        mcp::start(&inner, mcp_receiver);
        for (info, conversation) in threads {
            let at = last_activity.get(&info.id).copied();
            let agent = inner.start_thread(info, conversation);
            if let Some(at) = at {
                agent.set_last_activity(at);
            }
        }
        archive::start_sweeper(Arc::downgrade(&inner));
        schedule::start(Arc::downgrade(&inner));
        context_refresh::start_drift_watch(Arc::downgrade(&inner));
        merging::start_watch(Arc::downgrade(&inner));
        inner.watch_dev_folders();
        if let Err(e) = std::fs::create_dir_all(inner.store.skills_dir()) {
            tracing::warn!("can't make the personal skills folder: {e}");
        }
        inner.watch_skills();
        runtimes::prepare_guards(&inner);
        // Tests never reach the network.
        #[cfg(not(test))]
        inner.refresh_models(None);
        #[cfg(not(test))]
        marketplace::start_update_checks(&inner);
        #[cfg(not(test))]
        managed_extensions::start(&inner);
        recovery::announce_interrupted(&inner.emitter, &interrupted, quit);
        inner.resume_merge_requests(&interrupted);
        inner.mark_lost_processes();
        inner.close_interrupted_replies();
        Ok(Self { inner })
    }

    /// Flush buffered log writes and stop MCP servers. Call before exiting.
    pub fn shutdown(&self) {
        self.inner.schedules.stop();
        // Before flushing, so the processes' final records reach the log.
        self.inner.processes.shutdown();
        self.inner.store.flush();
        self.inner.store.wait_for_saves();
        self.inner.store.mark_clean_exit();
        // MCP clients clean up through the runtime, which this may be outside of.
        let _runtime = self.inner.runtime.enter();
        self.inner.mcp.shutdown();
    }

    pub fn snapshot(&self) -> Vec<Envelope> {
        self.inner.emitter.snapshot()
    }

    /// What the UI starts from: the history plus the last `seq` it covers.
    pub fn snapshot_for_ui(&self) -> Snapshot {
        self.inner.emitter.snapshot_for_ui()
    }

    // ---- Projects ---------------------------------------------------------

    pub fn projects(&self) -> Vec<Project> {
        self.inner.projects.lock().expect("projects lock").clone()
    }

    pub async fn add_project(&self, path: &str) -> Result<Project> {
        let path = Path::new(path)
            .canonicalize()
            .with_context(|| format!("Cannot open {path}"))?;
        if !path.is_dir() {
            bail!("{} is not a folder", path.display());
        }
        let (project, added) = self.register_project(&path).await?;
        let prefs = self.inner.prefs();
        let wants_context = added
            && self.settings().has_api_key
            && prefs.bool(keys::PROJECT_CONTEXT)
            && prefs.bool(keys::BUILD_CONTEXT_AUTOMATICALLY);
        if wants_context && let Err(e) = self.inner.start_context_agent(&project.id).await {
            tracing::warn!("couldn't start building project context: {e:#}");
        }
        Ok(project)
    }

    /// Set the model for new threads in a project, or go back to the global
    /// default with `None`. Threads that exist keep their own model.
    pub fn set_project_model(&self, project_id: &str, model: Option<String>) -> Result<Project> {
        let mut projects = self.inner.projects.lock().expect("projects lock");
        let mut changed = projects.clone();
        let project = changed
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow!("No project {project_id}"))?;
        project.default_model = model.filter(|m| !m.trim().is_empty());
        let project = project.clone();
        self.inner.store.save_projects(&changed)?;
        *projects = changed;
        Ok(project)
    }

    /// Remember a (canonical) folder as a project; `false` if it already was one.
    async fn register_project(&self, path: &Path) -> Result<(Project, bool)> {
        let path_str = path.to_string_lossy().into_owned();
        let id = new_id("p");
        let project = Project {
            id: id.clone(),
            name: path
                .file_name()
                .map_or_else(|| path_str.clone(), |n| n.to_string_lossy().into_owned()),
            path: path_str,
            is_git: git::is_repo(path).await,
            default_model: None,
        };
        // An already-known folder comes back as the existing project, with its own id.
        let stored = self.inner.insert_project(project)?;
        let added = stored.id == id;
        Ok((stored, added))
    }

    // ---- Agents -----------------------------------------------------------

    /// Start a thread in its own worktree and send it the first message.
    pub async fn create_thread(&self, new: NewThread) -> Result<AgentId> {
        self.create_thread_at(new, None).await
    }

    /// Start a thread whose worktree begins at commit `base` rather than at
    /// the project's HEAD. With a base, it fails rather than work in place.
    async fn create_thread_at(&self, new: NewThread, base: Option<&str>) -> Result<AgentId> {
        let NewThread {
            project_id,
            prompt,
            options,
            attachments,
            share_with,
            focus_file,
        } = new;
        let project = self.inner.project(&project_id)?;
        let routing = self.inner.plan_mentions(
            Some(&project.id),
            None,
            &prompt,
            !attachments.is_empty(),
            &share_with,
        )?;
        let id = new_id("t");
        // Saved before the thread exists, so a file that can't be read stops it from starting.
        let mut message = self.inner.user_message(&id, &prompt, &attachments)?;
        message.by = self.inner.author(&project.id);
        let title = match (&focus_file, attachments.first()) {
            (Some(path), _) => focus::file_title(path),
            (None, Some(file)) if prompt.trim().is_empty() => title_from(&file.name),
            _ => title_from(&prompt),
        };
        let workspace = self
            .inner
            .prepare_workspace(&project, &title, &id, base)
            .await?;
        if base.is_some() && workspace.branch.is_none() {
            bail!("A thread from a branch needs its own worktree, and this project can't have one");
        }
        if let Some(path) = &focus_file {
            let roots = Roots {
                cwd: workspace.cwd.clone(),
                artifacts: self.inner.store.artifacts_dir(&id),
            };
            let has_base = workspace.base_sha.is_some();
            self.inner
                .focus_message(&id, &roots, has_base, path, &mut message)?;
        }
        let first = FirstMessage {
            message,
            routing,
            focus: focus_file,
        };
        // Commits made outside Muon may call for a context update.
        self.inner.check_context_drift_soon(&project.id);
        self.start_thread_in(&project, id, title, first, options, workspace)
            .await
    }

    /// Start a thread working in `workspace` and send it its first message.
    async fn start_thread_in(
        &self,
        project: &Project,
        id: AgentId,
        title: String,
        first: FirstMessage,
        options: AgentOptions,
        workspace: Workspace,
    ) -> Result<AgentId> {
        let FirstMessage {
            message,
            routing,
            focus,
        } = first;
        let info = AgentInfo {
            id: id.clone(),
            parent_id: None,
            root_id: id.clone(),
            project_id: project.id.clone(),
            kind: AgentKind::Thread,
            title,
            color: self.inner.next_color(),
            options,
            cwd: workspace.cwd.to_string_lossy().into_owned(),
            branch: workspace.branch,
            forked_from: None,
            created_at: now_ms(),
            updates_context: false,
            runner: None,
            started_by: message.by.clone(),
        };
        let conversation = Conversation {
            base_sha: workspace.base_sha,
            // A thread about a file keeps the file's name.
            title_locked: focus.is_some(),
            ..Conversation::default()
        };
        let agent = self.inner.start_thread(info.clone(), conversation);
        agent.emit(&self.inner.emitter, AgentEvent::Spawned { agent: info });
        if let Some(reason) = workspace.in_place {
            let message = reason.notice().to_owned();
            agent.emit(&self.inner.emitter, AgentEvent::Notice { message });
        }
        self.inner.save(&agent).await;
        match &focus {
            Some(path) => self.inner.announce_focus(&agent, path),
            None => self.inner.title_from_first_message(&agent, &message),
        }
        self.inner
            .group_from_first_message(&agent, &message, focus.as_deref());
        match routing {
            Some(routing) => self.inner.dispatch_mentions(&agent, routing, message)?,
            None => agent.queue_message(message, None)?,
        }
        Ok(id)
    }

    /// Send a message. A thread that's working gets it at its next step
    /// (`Steer`) or as a new turn after this one (`Queue`); an idle thread
    /// starts a turn right away. Attached files are saved with the thread's
    /// artifacts as soon as they arrive, even if delivered later. A message
    /// that mentions external agents goes to them (docs/external-agents.md §4).
    /// A subagent that isn't running gets it as a direct chat (see `direct_chat`).
    pub fn send_message(&self, agent_id: &str, new: NewMessage) -> Result<()> {
        let NewMessage {
            text,
            mode,
            attachments,
            share_with,
            focus_file,
        } = new;
        let agent = match self.inner.agent(agent_id) {
            Ok(agent) if agent.inbox().is_some() => agent,
            Ok(_) => bail!("This subagent is working. Message it once it has finished."),
            // Not running: a finished, stopped or interrupted subagent.
            Err(_) if attachments.is_empty() => {
                return self.inner.chat_with_subagent(agent_id, &text);
            }
            Err(_) => bail!("Files can only be attached to messages to threads"),
        };
        let routing = self.inner.plan_mentions(
            Some(&agent.info.project_id),
            Some(&agent.info.id),
            &text,
            !attachments.is_empty(),
            &share_with,
        )?;
        let mut message = self
            .inner
            .user_message(&agent.info.root_id, &text, &attachments)?;
        message.by = self.inner.author(&agent.info.project_id);
        if let Some(by) = &message.by
            && self.inner.over_budget(&agent.info.project_id, by)
        {
            let quota = ChamberError::new(
                crate::chamber::ErrorCode::QuotaExceeded,
                "Your daily budget here is used up",
            );
            return Err(quota.into());
        }
        if let Some(path) = &focus_file {
            if agent.info.id != agent.info.root_id {
                bail!("Only threads can be asked about a file");
            }
            let roots = self.inner.roots(&agent);
            let has_base = agent.info.branch.is_some();
            self.inner
                .focus_message(&agent.info.id, &roots, has_base, path, &mut message)?;
            self.inner.announce_focus(&agent, path);
        }
        // A message before a merge request's turn ends drops the request.
        self.inner.merge_overtaken(&agent);
        match routing {
            Some(routing) => self.inner.dispatch_mentions(&agent, routing, message),
            None => self.inner.deliver(&agent, message, mode).map(drop),
        }
    }

    /// Run a thread's last step again after it failed (e.g. the network was
    /// down too long), without the user retyping anything.
    pub async fn retry_turn(&self, agent_id: &str) -> Result<()> {
        let agent = self.inner.agent(agent_id)?;
        if agent.inbox().is_none() {
            bail!("Only threads can be retried");
        }
        let unanswered = agent
            .conversation
            .lock()
            .await
            .messages
            .last()
            .is_some_and(|m| m["role"] == "user");
        if agent.is_busy() || !unanswered {
            bail!("There's no failed step to retry");
        }
        agent.queue_retry()
    }

    /// Continue a thread whose turn was cut off when Muon closed ("Resume"),
    /// without the user typing. Recovery left its history ending in a note
    /// the model hasn't answered, so this runs that step like `retry_turn`;
    /// a history the model already answered gets a note to carry on.
    pub async fn resume_turn(&self, agent_id: &str) -> Result<()> {
        let agent = self.inner.agent(agent_id)?;
        if agent.inbox().is_none() {
            bail!("Only threads can be resumed");
        }
        if agent.is_busy() {
            bail!("This thread is already running");
        }
        let unanswered = agent
            .conversation
            .lock()
            .await
            .messages
            .last()
            .is_some_and(|m| m["role"] == "user");
        if !unanswered {
            self.inner
                .leave_note(&agent.info.id, recovery::CONTINUE_NOTE.into());
        }
        agent.queue_retry()
    }

    /// Withdraw a message sent while the agent was working, before it's delivered.
    pub fn cancel_queued_message(&self, agent_id: &str, message_id: &str) -> Result<()> {
        let agent = self.inner.agent(agent_id)?;
        if !agent.withdraw(message_id) {
            bail!("That message was already delivered");
        }
        let message_id = message_id.to_owned();
        agent.emit(
            &self.inner.emitter,
            AgentEvent::MessageCancelled { message_id },
        );
        Ok(())
    }

    /// "Interrupt now" on a message sent while the agent worked: stop the
    /// current turn, as `cancel` does, and run that message next with its
    /// attachments. The other waiting messages stay queued, in order, after it.
    pub fn interrupt_with(&self, agent_id: &str, message_id: &str) -> Result<()> {
        let agent = self.inner.agent(agent_id)?;
        agent.interrupt_with(message_id)?;
        self.inner.external.cancel(agent_id);
        Ok(())
    }

    pub async fn configure(&self, agent_id: &str, options: AgentOptions) -> Result<()> {
        let agent = self.inner.agent(agent_id)?;
        *agent.options.lock().expect("options lock") = options.clone();
        agent.emit(&self.inner.emitter, AgentEvent::Configured { options });
        if agent.inbox().is_some() {
            self.inner.save(&agent).await;
        }
        Ok(())
    }

    /// Stop the agent's current turn, including any subagents it started.
    /// Stopping a subagent that already finished does nothing.
    pub fn cancel(&self, agent_id: &str) -> Result<()> {
        self.inner.external.cancel(agent_id);
        match self.inner.agent(agent_id) {
            Ok(agent) => {
                agent.cancel();
                // Stopping also drops what was waiting to be said to it.
                for message_id in agent.withdraw_all() {
                    agent.emit(
                        &self.inner.emitter,
                        AgentEvent::MessageCancelled { message_id },
                    );
                }
            }
            Err(e) if self.inner.emitter.root_of(agent_id).is_none() => return Err(e),
            Err(_) => {}
        }
        Ok(())
    }

    pub fn resolve_permission(&self, request_id: &str, decision: PermissionDecision) -> Result<()> {
        self.inner.answering_permission(request_id)?;
        if self.inner.broker.resolve(request_id, decision) {
            Ok(())
        } else {
            bail!("This request is no longer pending")
        }
    }

    /// Branch a thread as it was at the end of `turn`: same history, and a new
    /// worktree starting from that turn's checkpoint.
    pub async fn fork(&self, agent_id: &str, turn: u32) -> Result<AgentId> {
        let source = self.inner.agent(agent_id)?;
        if source.inbox().is_none() {
            bail!("Only threads can be forked");
        }
        let (conversation, checkpoint) = {
            let c = source.conversation.lock().await;
            let end = *c
                .turn_ends
                .get((turn as usize).wrapping_sub(1))
                .ok_or_else(|| anyhow!("No turn {turn}"))?;
            let forked = Conversation {
                messages: c.messages[..end].to_vec(),
                turn_ends: c.turn_ends[..turn as usize].to_vec(),
                checkpoints: c
                    .checkpoints
                    .range(..=turn)
                    .map(|(k, v)| (*k, v.clone()))
                    .collect(),
                // Deliberately the source thread's base, not the checkpoint the
                // fork starts from: the fork's Changes show everything since
                // the original base, including the turns it inherited.
                base_sha: c.base_sha.clone(),
                // A fork starts active even when branched from a thread in Done.
                archived: false,
                pinned: false,
                // The fork has its own subject from here on, so it may be renamed again.
                title_locked: false,
                // It shows under the thread it came from, not in a folder.
                folder_id: None,
                folder_locked: false,
                // A fork starts right away, whatever its source waited for.
                schedule: None,
                // Its source's reminders stay with the source.
                reminders: Vec::new(),
            };
            (forked, c.checkpoints.get(&turn).cloned())
        };
        let checkpoint = checkpoint.ok_or_else(|| {
            anyhow!("Forking needs a git repository with a checkpoint for turn {turn}")
        })?;

        let project = self.inner.project(&source.info.project_id)?;
        let id = new_id("t");
        let workspace = self
            .inner
            .prepare_workspace(&project, &source.title(), &id, Some(&checkpoint))
            .await?;
        let info = AgentInfo {
            id: id.clone(),
            parent_id: Some(source.info.id.clone()),
            root_id: id.clone(),
            project_id: project.id,
            kind: AgentKind::Fork,
            // The parent's title, until the fork's own subject changes it.
            title: source.title(),
            color: self.inner.next_color(),
            options: source.options(),
            cwd: workspace.cwd.to_string_lossy().into_owned(),
            branch: workspace.branch,
            forked_from: Some(ForkOrigin {
                agent_id: source.info.id.clone(),
                turn,
            }),
            created_at: now_ms(),
            updates_context: false,
            runner: None,
            started_by: None,
        };
        self.inner.store.copy_artifacts(&source.info.root_id, &id)?;
        let agent = self.inner.start_thread(info.clone(), conversation);
        agent.emit(&self.inner.emitter, AgentEvent::Spawned { agent: info });
        agent.set_status(&self.inner.emitter, AgentStatus::Idle, None);
        self.inner.save(&agent).await;
        Ok(id)
    }

    // ---- Shared projects (docs/multiplayer/plan.md §2, R0) -----------------
    // Each owner replaces its stub with one line into its own module.

    /// Run `agent`'s turn against any [`TurnHost`]: this engine, or a Chamber host.
    pub async fn run_turn_with(&self, agent: &str, host: Arc<dyn TurnHost>) -> Result<()> {
        runner::run_turn_with(&self.inner, agent, host).await
    }

    /// Start sharing `project` with `roster`, under `policy`.
    pub fn share_project(
        &self,
        project: &str,
        roster: Roster,
        policy: ProjectPolicy,
    ) -> Result<()> {
        self.inner.share_project(project, roster, policy)
    }

    /// Someone joined or left a shared project, or their role changed.
    pub fn update_roster(&self, project: &str, change: RosterChange) -> Result<()> {
        self.inner.update_roster(project, change)
    }

    /// On the host: one turn command from `member`'s Muon, after the role check.
    pub async fn serve_turn(
        &self,
        member: &MemberId,
        cmd: TurnCommand,
    ) -> Result<serde_json::Value> {
        self.serve_remote_turn(member, cmd).await
    }

    /// On a client: run an offered turn here, with this Muon's own providers, against its host.
    pub async fn claim_remote_turn(&self, link: Arc<dyn TurnLink>, offer: TurnOffer) -> Result<()> {
        self.run_remote_turn(link, offer).await
    }
}

/// When each thread, counting its subagents, last recorded anything.
fn last_activity_by_thread(history: &EventHistory) -> HashMap<AgentId, Millis> {
    let mut roots: HashMap<&str, &str> = HashMap::new();
    let mut last: HashMap<AgentId, Millis> = HashMap::new();
    for envelope in history.events() {
        if let AgentEvent::Spawned { agent } = &envelope.event {
            roots.insert(&agent.id, &agent.root_id);
        }
        if let Some(root) = roots.get(envelope.agent_id.as_str()) {
            let at = last.entry((*root).to_owned()).or_default();
            *at = (*at).max(envelope.at);
        }
    }
    last
}

/// Agents whose last recorded status was active, as (thread, agent).
fn interrupted_agents(history: &EventHistory) -> Vec<(AgentId, AgentId)> {
    let mut roots: HashMap<&str, &str> = HashMap::new();
    let mut last_status: HashMap<&str, AgentStatus> = HashMap::new();
    for envelope in history.events() {
        match &envelope.event {
            AgentEvent::Spawned { agent } => {
                roots.insert(&agent.id, &agent.root_id);
            }
            AgentEvent::Status { status, .. } => {
                last_status.insert(&envelope.agent_id, *status);
            }
            _ => {}
        }
    }
    let mut interrupted: Vec<(AgentId, AgentId)> = last_status
        .into_iter()
        .filter(|(_, status)| status.is_active())
        .filter_map(|(agent, _)| {
            roots
                .get(agent)
                .map(|root| (root.to_string(), agent.to_string()))
        })
        .collect();
    interrupted.sort();
    interrupted
}

fn new_id(prefix: &str) -> String {
    format!(
        "{prefix}_{}",
        &uuid::Uuid::new_v4().simple().to_string()[..12]
    )
}

/// The first line of the prompt, shortened at a word boundary.
fn title_from(prompt: &str) -> String {
    const MAX: usize = 60;
    let line = prompt
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("New thread");
    if line.chars().count() <= MAX {
        return line.to_owned();
    }
    let cut: String = line.chars().take(MAX).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
}

/// Agents never work directly in the home folder or `/`: every file the
/// user has would be inside their working directory, guarded only by the
/// short list of protected places (`tools::protected`).
fn refuse_whole_disk_in_place(path: &Path) -> Result<()> {
    let home = dirs::home_dir().and_then(|home| home.canonicalize().ok());
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if path.parent().is_none() || Some(&path) == home.as_ref() {
        bail!(
            "Agents can't work directly in {}. Open a project folder inside it, or make it a git \
             repository so agents work in a worktree.",
            path.display()
        );
    }
    Ok(())
}

/// Up to the last four ASCII alphanumerics of an id, to tell branch and
/// folder names apart. Safe for any id, including short or hand-edited ones.
fn id_suffix(id: &str) -> String {
    let usable: Vec<char> = id.chars().filter(char::is_ascii_alphanumeric).collect();
    usable[usable.len().saturating_sub(4)..].iter().collect()
}

fn slugify(text: &str) -> String {
    let words: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(5)
        .map(str::to_ascii_lowercase)
        .collect();
    if words.is_empty() {
        "thread".into()
    } else {
        words.join("-")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_never_work_in_place_at_home_or_the_root() {
        assert!(refuse_whole_disk_in_place(Path::new("/")).is_err());
        if let Some(home) = dirs::home_dir() {
            let refused = refuse_whole_disk_in_place(&home).unwrap_err();
            assert!(refused.to_string().contains("Open a project folder"));
        }
        let project = tempfile::tempdir().unwrap();
        assert!(refuse_whole_disk_in_place(project.path()).is_ok());
    }

    #[test]
    fn titles_and_slugs() {
        assert_eq!(
            title_from("\n  Fix the flaky cart test\nmore"),
            "Fix the flaky cart test"
        );
        let long = "Add Stripe checkout to the cart page and reuse our Button and the server action pattern";
        assert_eq!(
            title_from(long),
            "Add Stripe checkout to the cart page and reuse our Button…"
        );
        assert_eq!(
            slugify("Add Stripe checkout: v2!"),
            "add-stripe-checkout-v2"
        );
        assert_eq!(slugify("¿?"), "thread");
    }

    #[test]
    fn id_suffixes_never_panic() {
        assert_eq!(id_suffix("p_1a2b3c4d5e6f"), "5e6f");
        assert_eq!(id_suffix("p1"), "p1");
        assert_eq!(id_suffix(""), "");
        assert_eq!(id_suffix("projé/../ü"), "proj");
    }
}
