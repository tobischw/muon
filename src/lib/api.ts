// Typed wrappers around the Tauri commands in src-tauri/src/commands.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentId,
  AgentOptions,
  LayoutSpec,
  ArtifactFile,
  AttachmentUpload,
  AutoGroupResult,
  ChangedFile,
  CodeHookRegistration,
  Envelope,
  Snapshot,
  ExtensionAgentCall,
  ExternalAgentSummary,
  DiscoveredAgent,
  ExtensionCommandOutput,
  ExtensionDetail,
  ExtensionList,
  ExtensionSummary,
  FetchRequest,
  FetchResponse,
  FileAccess,
  AgentContact,
  FileShareDecision,
  FileVersions,
  CreateBranch,
  CreateBranchOutcome,
  GitBranches,
  GitCommitFiles,
  GitComparison,
  GitLog,
  HookOutput,
  InstallPlan,
  InstallRequest,
  JsonValue,
  MarketplaceDetail,
  MarketplaceQuery,
  MarketplaceRating,
  MarketplaceResults,
  MarketplaceSourceSummary,
  McpServerAdd,
  McpServerStatus,
  MemoryScope,
  MergeOutcome,
  MessageMode,
  ModelInfo,
  ModelProfileSummary,
  NewProject,
  ProjectContext,
  ProjectMemory,
  ProjectHookFileStatus,
  SkillDisabled,
  SkillInfo,
  SkillList,
  SkillOrigin,
  QuestionAnswer,
  PermissionDecision,
  Preferences,
  Profile,
  ProcessId,
  ProcessInfo,
  ProcessLog,
  Project,
  ProjectId,
  RunnerId,
  RunnerProfile,
  RunnerSummary,
  AwayRuns,
  CreatedInvite,
  DeviceId,
  InviteId,
  InvitePreview,
  InviteSummary,
  JoinStatus,
  MemberEntry,
  MemberId,
  PermissionMode,
  PresencePlace,
  Reachability,
  TeamDirectory,
  TeamServer,
  TeamSso,
  Role,
  TeamInfo,
  TurnMode,
  TurnOfferReason,
  ProviderLimits,
  ProviderSummary,
  RecurringRequest,
  RecurringSchedule,
  ScheduleEdit,
  ScheduleRequest,
  SearchHit,
  SearchOptions,
  Settings,
  StorageOp,
  TaskOp,
  ThreadFolder,
  EngineEvent,
  EngineInfo,
  UiContributions,
} from "./protocol";
import {
  normalizeContributions,
  normalizeExtension,
  normalizeExtensionDetail,
  normalizeExtensionList,
  normalizeExternalAgent,
  normalizeHookFile,
  normalizeMcpServer,
  normalizeProcess,
  normalizeProvider,
} from "./normalize";

export const EVENT_CHANNEL = "muon://event";

export function onAgentEvent(handler: (env: Envelope) => void): Promise<UnlistenFn> {
  return listen<Envelope>(EVENT_CHANNEL, (e) => handler(e.payload));
}

export const ENGINE_EVENT_CHANNEL = "muon://engine-event";

export function onEngineEvent(handler: (event: EngineEvent) => void): Promise<UnlistenFn> {
  return listen<EngineEvent>(ENGINE_EVENT_CHANNEL, (e) => handler(e.payload));
}

/** A `muon://join#…` link opened Muon; `takeJoinLink` has it. Must match src-tauri/src/join_links.rs. */
export const JOIN_LINK_CHANNEL = "muon://join-link";

export function onJoinLink(handler: () => void): Promise<UnlistenFn> {
  return listen(JOIN_LINK_CHANNEL, () => handler());
}

/** Folders were dropped on the Dock icon; `takeOpenedFolders` has them. Must match src-tauri/src/opened_folders.rs. */
export const OPENED_FOLDERS_CHANNEL = "muon://opened-folders";

export function onOpenedFolders(handler: () => void): Promise<UnlistenFn> {
  return listen(OPENED_FOLDERS_CHANNEL, () => handler());
}

/** Browser panel pages (src-tauri/src/browser). Must match PAGE_EVENT there. */
export const BROWSER_PAGE_EVENT = "muon://browser";

/** What changed on a browser page; only the fields that did are set. */
export interface BrowserPageEvent {
  id: string;
  url?: string;
  title?: string;
  loading?: boolean;
  favicon?: string;
  canGoBack?: boolean;
  canGoForward?: boolean;
}

/** Where a browser page goes, in CSS pixels of the app's viewport. */
export interface BrowserBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type BrowserCommand = "back" | "forward" | "reload" | "stop";

export function onBrowserPage(handler: (event: BrowserPageEvent) => void): Promise<UnlistenFn> {
  return listen<BrowserPageEvent>(BROWSER_PAGE_EVENT, (e) => handler(e.payload));
}

/** A pop-out window was closed (features/popout); the payload is its id. Must match src-tauri/src/popout.rs. */
export const POPOUT_CLOSED_CHANNEL = "muon://popout-closed";
/** A pop-out window moved or was resized. Must match src-tauri/src/popout.rs. */
export const POPOUT_BOUNDS_CHANNEL = "muon://popout-bounds";

/** Where a pop-out window is, in logical pixels. */
export interface PopoutBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export function onPopoutClosed(handler: (id: string) => void): Promise<UnlistenFn> {
  return listen<string>(POPOUT_CLOSED_CHANNEL, (e) => handler(e.payload));
}

export function onPopoutBounds(handler: (id: string, bounds: PopoutBounds) => void): Promise<UnlistenFn> {
  return listen<{ id: string; bounds: PopoutBounds }>(POPOUT_BOUNDS_CHANNEL, (e) => handler(e.payload.id, e.payload.bounds));
}

// Results whose fields grew since the engine may have been built are filled in (normalize.ts).
export const api = {
  // Protocol handshake (features/handshake)
  /** What the running engine was built from. Rejects on an engine older than the handshake. */
  engineInfo: () => invoke<EngineInfo>("engine_info"),
  /** Quits so `pnpm dev:steady`'s launcher rebuilds and reopens Muon; only when `canRestart`. */
  restartApp: () => invoke<void>("restart_app"),

  // Browser panel pages (features/browser): native webviews over the panel, by panel id
  /** Opens a page at `bounds`; opening an open one only moves it. */
  browserOpen: (id: string, url: string, bounds: BrowserBounds) => invoke<void>("browser_open", { id, url, bounds }),
  /** Moves a page and shows it; null hides it. */
  browserPlace: (id: string, bounds: BrowserBounds | null) => invoke<void>("browser_place", { id, bounds }),
  browserNavigate: (id: string, url: string) => invoke<void>("browser_navigate", { id, url }),
  browserCommand: (id: string, command: BrowserCommand) => invoke<void>("browser_command", { id, command }),
  browserClose: (id: string) => invoke<void>("browser_close", { id }),

  // Pop-out windows (features/popout)
  /** Opens pop-out `id` in a window of its own, at `bounds` when they're still on a screen. */
  popoutOpen: (id: string, title: string, bounds: PopoutBounds | null) => invoke<void>("popout_open", { id, title, bounds }),
  /** Brings pop-out `id` forward; false when it isn't open. */
  popoutFocus: (id: string) => invoke<boolean>("popout_focus", { id }),

  // Projects
  listProjects: () => invoke<Project[]>("list_projects"),
  addProject: (path: string) => invoke<Project>("add_project", { path }),
  /** Sets the model for new threads in the project; `null` goes back to the global default. */
  setProjectModel: (projectId: ProjectId, model: string | null) => invoke<Project>("set_project_model", { projectId, model }),
  /**
   * Creates a project folder (under the `projects.root` setting) from a prompt: git init, seeds its
   * context from the prompt, and starts the first thread in it. `name` overrides the folder name.
   * `shareWith`: external agents the prompt mentions that the user agreed to share the thread with.
   */
  createProject: (
    prompt: string,
    options: AgentOptions,
    name: string | null = null,
    shareWith: string[] = [],
    attachments: AttachmentUpload[] = [],
  ) => invoke<NewProject>("create_project", { prompt, options, name, shareWith, attachments }),
  /** The project's context document, or null until one is built. */
  projectContext: (projectId: ProjectId) => invoke<ProjectContext | null>("project_context", { projectId }),
  setProjectContext: (projectId: ProjectId, text: string) =>
    invoke<ProjectContext>("set_project_context", { projectId, text }),
  /** Starts a `context` agent that rebuilds the document; returns its id. */
  rebuildProjectContext: (projectId: ProjectId) => invoke<AgentId>("rebuild_project_context", { projectId }),
  /** Null when the document already describes the project's current commit. */
  updateProjectContext: (projectId: ProjectId) => invoke<AgentId | null>("update_project_context", { projectId }),
  /** The project's memory: the entries of its shared MEMORY.md and the user's private ones. */
  projectMemory: (projectId: ProjectId) => invoke<ProjectMemory>("project_memory", { projectId }),
  /** Adds an entry, or puts it in place of `replaces`; returns the memory after. */
  saveMemory: (projectId: ProjectId, scope: MemoryScope, text: string, replaces: string | null = null) =>
    invoke<ProjectMemory>("save_memory", { projectId, scope, text, replaces }),
  removeMemory: (projectId: ProjectId, scope: MemoryScope, text: string) =>
    invoke<ProjectMemory>("remove_memory", { projectId, scope, text }),

  // Skills (docs/skills.md)
  /**
   * The project's skills, its own, the user's and its extensions', the ones that lose a name clash
   * marked. Without a project: the skills a project made from a prompt starts with.
   */
  listSkills: (projectId: ProjectId | null) => invoke<SkillList>("list_skills", { projectId }),
  /** Writes a new skill's SKILL.md into the project's `.muon/skills` or `~/.muon/skills`. */
  createSkill: (projectId: ProjectId, origin: SkillOrigin, name: string, description: string) =>
    invoke<SkillInfo>("create_skill", { projectId, origin, name, description }),
  /** Deletes a project or personal skill's folder; `path` is its SKILL.md. */
  deleteSkill: (projectId: ProjectId, path: string) => invoke<void>("delete_skill", { projectId, path }),
  /** Turns the skill called `name` on (`null`), or off in the project or everywhere. */
  setSkillDisabled: (projectId: ProjectId, name: string, disabled: SkillDisabled | null) =>
    invoke<SkillList>("set_skill_disabled", { projectId, name, disabled }),
  /** A file inside one of the project's skills, or the user's own. */
  readSkillFile: (projectId: ProjectId, path: string) => invoke<string>("read_skill_file", { projectId, path }),
  /** Opens a skill's file in the app the system edits it with. */
  openSkillFile: (projectId: ProjectId, path: string) => invoke<void>("open_skill_file", { projectId, path }),

  // Agents
  /** Every event recorded so far, in order. Fold these before subscribing to live events. */
  snapshot: () => invoke<Snapshot>("snapshot"),
  /**
   * `shareWith`: external agents the first message mentions that the user agreed to share the thread with.
   * `focusFile`: a worktree path the thread is about; it's named after the file and the model is told.
   */
  createThread: (
    projectId: ProjectId,
    prompt: string,
    options: AgentOptions,
    attachments: AttachmentUpload[] = [],
    shareWith: string[] = [],
    focusFile: string | null = null,
    /** The runner to run on; absent for the default target (`runners.defaultTarget`). */
    target: RunnerId | null = null,
  ) => invoke<AgentId>("create_thread", { projectId, prompt, options, attachments, shareWith, focusFile, target }),
  /**
   * Sends a message. While the agent works, `steer` (default) delivers it at its next step and
   * `queue` delivers it as a new turn after the current one; both emit `messageQueued` first.
   * A message that @-mentions external agents goes to them; `shareWith` names those the user just
   * agreed to share the thread with (docs/external-agents.md).
   */
  sendMessage: (
    agentId: AgentId,
    text: string,
    mode: MessageMode = "steer",
    attachments: AttachmentUpload[] = [],
    shareWith: string[] = [],
    /** Makes this worktree path the subject of the thread's conversation (emits `fileFocused`). */
    focusFile: string | null = null,
  ) => invoke<void>("send_message", { agentId, text, mode, attachments, shareWith, focusFile }),
  /** Withdraws a queued message that hasn't been delivered yet. */
  cancelQueuedMessage: (agentId: AgentId, messageId: string) =>
    invoke<void>("cancel_queued_message", { agentId, messageId }),
  /** Stops the current turn and runs this waiting message next; the rest stay queued. */
  interruptWithMessage: (agentId: AgentId, messageId: string) =>
    invoke<void>("interrupt_with_message", { agentId, messageId }),
  /** Runs a thread's failed last step again, without a new message. */
  retryTurn: (agentId: AgentId) => invoke<void>("retry_turn", { agentId }),
  /** Continues a thread whose turn was cut off when Muon closed, without a new message. */
  resumeTurn: (agentId: AgentId) => invoke<void>("resume_turn", { agentId }),
  /** Submits a widget's input values to the agent that showed it. */
  submitWidget: (agentId: AgentId, widgetId: string, values: Record<string, JsonValue>) =>
    invoke<void>("submit_widget", { agentId, widgetId, values }),
  /** Runs a widget button's `run` command (permission rules apply); emits `widgetCommandRan`. */
  runWidgetCommand: (agentId: AgentId, widgetId: string, command: string) =>
    invoke<void>("run_widget_command", { agentId, widgetId, command }),
  /** Dismisses a pinned widget (emits `widgetDismissed`); its agent hears about it at its next step. */
  dismissWidget: (agentId: AgentId, widgetId: string) => invoke<void>("dismiss_widget", { agentId, widgetId }),
  /** Suggests a layout to everyone in a shared project, in the thread's transcript. */
  shareLayout: (agentId: AgentId, title: string, spec: LayoutSpec) => invoke<void>("share_layout", { agentId, title, spec }),
  /** Edits an agent's task list (emits `tasksChanged`); the agent hears about it at its next step. */
  editTasks: (agentId: AgentId, ops: TaskOp[]) => invoke<void>("edit_tasks", { agentId, ops }),
  configureAgent: (agentId: AgentId, options: AgentOptions) =>
    invoke<void>("configure_agent", { agentId, options }),
  cancelAgent: (agentId: AgentId) => invoke<void>("cancel_agent", { agentId }),
  /** Deletes a thread for good: its history, artifacts, subagents, worktree and branch. */
  deleteThread: (agentId: AgentId) => invoke<void>("delete_thread", { agentId }),
  /** Pins a thread (kept on top, never auto-archived) or unpins it. */
  pinThread: (agentId: AgentId, pinned: boolean) => invoke<void>("pin_thread", { agentId, pinned }),
  /** Renames a thread. It's never named automatically again. */
  renameThread: (agentId: AgentId, title: string) => invoke<void>("rename_thread", { agentId, title }),
  /** Moves a thread to Done (`true`) or reopens it. Sending a message also reopens it. */
  archiveThread: (agentId: AgentId, archived: boolean) => invoke<void>("archive_thread", { agentId, archived }),
  // Sidebar folders, per project. Changes arrive as `foldersChanged` engine events and `movedToFolder` agent events.
  folders: (projectId: ProjectId) => invoke<ThreadFolder[]>("folders", { projectId }),
  createFolder: (projectId: ProjectId, name: string, parentId: string | null = null) =>
    invoke<ThreadFolder>("create_folder", { projectId, name, parentId }),
  renameFolder: (projectId: ProjectId, folderId: string, name: string) =>
    invoke<void>("rename_folder", { projectId, folderId, name }),
  /** Moves a folder into `parentId` (null: top level) at `index` among its new siblings; also reorders. */
  moveFolder: (projectId: ProjectId, folderId: string, parentId: string | null, index: number) =>
    invoke<void>("move_folder", { projectId, folderId, parentId, index }),
  /** Its threads and subfolders move up to its parent; no thread is deleted. */
  deleteFolder: (projectId: ProjectId, folderId: string) => invoke<void>("delete_folder", { projectId, folderId }),
  /** `null` moves the thread back to the top level. */
  moveThreadToFolder: (agentId: AgentId, folderId: string | null) =>
    invoke<void>("move_thread_to_folder", { agentId, folderId }),
  /** Groups a project's active unlocked threads into folders using a cheap model. */
  autoGroupThreads: (projectId: ProjectId) => invoke<AutoGroupResult>("auto_group_threads", { projectId }),
  forkThread: (agentId: AgentId, turn: number) => invoke<AgentId>("fork_thread", { agentId, turn }),
  /** Answers an agent's questions; `null` skips them. */
  answerQuestion: (requestId: string, answers: QuestionAnswer[] | null) =>
    invoke<void>("answer_question", { requestId, answers }),
  resolvePermission: (requestId: string, decision: PermissionDecision) =>
    invoke<void>("resolve_permission", { requestId, decision }),

  // Scheduled threads (docs/scheduled-threads.md). Changes arrive as `scheduled`/`scheduleChanged`/… agent events.
  /** Creates a thread that waits for its trigger before running its prompt. */
  scheduleThread: (projectId: ProjectId, request: ScheduleRequest, target: RunnerId | null = null) =>
    invoke<AgentId>("schedule_thread", { projectId, request, target }),
  updateSchedule: (threadId: AgentId, edit: ScheduleEdit) => invoke<void>("update_schedule", { threadId, edit }),
  /** Deletes a scheduled thread that hasn't started (a `deleted` event follows). */
  cancelSchedule: (threadId: AgentId) => invoke<void>("cancel_schedule", { threadId }),
  /** Drops a reminder an agent set, before it goes off. */
  cancelReminder: (threadId: AgentId, reminderId: string) => invoke<void>("cancel_reminder", { threadId, reminderId }),
  /** Starts a scheduled thread without waiting for its trigger. */
  runScheduleNow: (threadId: AgentId) => invoke<void>("run_now", { threadId }),
  /** Answers an agent's `schedule_thread` proposal: an edit (maybe `{}`) confirms, `null` cancels. Returns the new thread. */
  resolveScheduleProposal: (proposalId: string, edit: ScheduleEdit | null) =>
    invoke<AgentId | null>("resolve_schedule_proposal", { proposalId, edit }),

  // Recurring schedules (docs/scheduled-threads.md §9), per project. Changes arrive as `recurringSchedulesChanged` engine events.
  recurringSchedules: (projectId: ProjectId) => invoke<RecurringSchedule[]>("recurring_schedules", { projectId }),
  createRecurringSchedule: (projectId: ProjectId, request: RecurringRequest) =>
    invoke<RecurringSchedule>("create_recurring_schedule", { projectId, request }),
  updateRecurringSchedule: (projectId: ProjectId, scheduleId: string, request: RecurringRequest) =>
    invoke<RecurringSchedule>("update_recurring_schedule", { projectId, scheduleId, request }),
  setRecurringScheduleEnabled: (projectId: ProjectId, scheduleId: string, enabled: boolean) =>
    invoke<void>("set_recurring_schedule_enabled", { projectId, scheduleId, enabled }),
  /** The threads it started stay. */
  deleteRecurringSchedule: (projectId: ProjectId, scheduleId: string) => invoke<void>("delete_recurring_schedule", { projectId, scheduleId }),
  /** Starts a run now; the next one stays when it was. Returns the new thread. */
  runRecurringNow: (projectId: ProjectId, scheduleId: string) => invoke<AgentId>("run_recurring_now", { projectId, scheduleId }),
  skipNextRecurringRun: (projectId: ProjectId, scheduleId: string) => invoke<void>("skip_next_recurring_run", { projectId, scheduleId }),

  // Processes: shell commands agents ran. Changes arrive as `processUpdated` events, output as `processOutput`.
  /** Tracked processes, of one thread or all, running first. */
  listProcesses: (threadId: AgentId | null = null) => invoke<ProcessInfo[]>("list_processes", { threadId }).then((list) => list.map(normalizeProcess)),
  /** Everything it printed so far (start and latest part), also after a restart. */
  processOutput: (processId: ProcessId) => invoke<ProcessLog>("process_output", { processId }),
  /** Stops a running process and everything it started (its process group). */
  stopProcess: (processId: ProcessId) => invoke<void>("stop_process", { processId }),
  /** Types `text` into a running background process's terminal (keys as a terminal sends them). */
  writeProcessInput: (processId: ProcessId, text: string) => invoke<void>("write_process_input", { processId, text }),
  /** Makes a running background process's terminal `cols` × `rows` cells. */
  resizeProcess: (processId: ProcessId, cols: number, rows: number) => invoke<void>("resize_process", { processId, cols, rows }),
  /** Starts the user's own shell in a thread's folder; it shows with the thread's processes. */
  openTerminal: (threadId: AgentId) => invoke<ProcessInfo>("open_terminal", { threadId }).then(normalizeProcess),
  /** Shares the user's terminal with its thread's agents, or stops; they hear at their next step. */
  shareTerminal: (processId: ProcessId, shared: boolean) => invoke<void>("share_terminal", { processId, shared }),

  // Code
  listChanges: (agentId: AgentId) => invoke<ChangedFile[]>("list_changes", { agentId }),
  fileVersions: (agentId: AgentId, path: string) =>
    invoke<FileVersions>("file_versions", { agentId, path }),
  /** The files one turn changed, between its checkpoint and the one before (or the base commit). */
  turnChanges: (agentId: AgentId, turn: number) => invoke<ChangedFile[]>("turn_changes", { agentId, turn }),
  turnFileVersions: (agentId: AgentId, turn: number, path: string) =>
    invoke<FileVersions>("turn_file_versions", { agentId, turn, path }),
  /** Restores a file to where its thread started; emits `fileDiscarded`. */
  discardFileChanges: (agentId: AgentId, path: string) => invoke<void>("discard_file_changes", { agentId, path }),
  listFiles: (agentId: AgentId) => invoke<string[]>("list_files", { agentId }),
  /** The threads and projects shown now, whose folders the engine watches for `filesChanged` instead of those before. */
  watchFiles: (threads: AgentId[], projects: ProjectId[]) => invoke<void>("watch_files", { threads, projects }),
  readFile: (agentId: AgentId, path: string) => invoke<string>("read_file", { agentId, path }),
  /** An image in the agent's worktree as a data: URL, for previews. */
  readAsset: (agentId: AgentId, path: string) => invoke<string>("read_asset", { agentId, path }),
  searchCode: (agentId: AgentId, query: string, options: SearchOptions) =>
    invoke<SearchHit[]>("search_code", { agentId, query, options }),
  commitThread: (agentId: AgentId, message: string) =>
    invoke<string>("commit_thread", { agentId, message }),
  /**
   * Asks the thread's agent to get its branch ready to merge (`mergeRequested`); Muon merges it into
   * the project's checkout once that turn ends cleanly. A remote runner's thread merges at once.
   */
  mergeThread: (agentId: AgentId) => invoke<MergeOutcome>("merge_thread", { agentId }),
  /** "Merge anyway": merges into the project's checkout now, without the agent; refused on conflicts. */
  mergeNow: (agentId: AgentId) => invoke<MergeOutcome>("merge_now", { agentId }),
  /** Drops the thread's pending merge request. */
  cancelMerge: (agentId: AgentId) => invoke<void>("cancel_merge", { agentId }),
  /**
   * Asks the thread's agent to bring the project branch's new commits into its branch, in its own
   * worktree (merging or rebasing per `threads.updateWith`), resolving any conflicts.
   */
  updateThread: (agentId: AgentId) => invoke<MergeOutcome>("update_thread", { agentId }),

  // Git panel: the project's repository on this machine. Everything but `gitFetch` and
  // `createBranch` only reads what's already fetched.
  gitBranches: (projectId: ProjectId) => invoke<GitBranches>("git_branches", { projectId }),
  /** One page of `rev`'s history, newest first; `more` says older commits follow. */
  gitLog: (projectId: ProjectId, rev: string, skip: number, limit: number) =>
    invoke<GitLog>("git_log", { projectId, rev, skip, limit }),
  gitCommitFiles: (projectId: ProjectId, rev: string) => invoke<GitCommitFiles>("git_commit_files", { projectId, rev }),
  /** `head` against `base`, as a pull request from one into the other. */
  gitCompare: (projectId: ProjectId, base: string, head: string) =>
    invoke<GitComparison>("git_compare", { projectId, base, head }),
  /** A file at two commits; with `from` null, it's new in `to`. */
  gitFileVersions: (projectId: ProjectId, from: string | null, to: string, path: string) =>
    invoke<FileVersions>("git_file_versions", { projectId, from, to, path }),
  /** `git fetch` for the project's remotes. */
  gitFetch: (projectId: ProjectId) => invoke<void>("git_fetch", { projectId }),
  /** Names a thread's current commit on origin and/or locally; never checks anything out. Ask before pushing. */
  createBranch: (threadId: AgentId, request: CreateBranch) =>
    invoke<CreateBranchOutcome>("create_branch", { threadId, request }),
  /** Starts a thread whose worktree begins at `base`, any branch or commit, on this machine. */
  createThreadFrom: (projectId: ProjectId, prompt: string, options: AgentOptions, base: string) =>
    invoke<AgentId>("create_thread_from", { projectId, prompt, options, base }),

  // Session artifacts. readFile, readAsset and fileVersions also accept "artifact:" paths.
  listArtifacts: (agentId: AgentId) => invoke<ArtifactFile[]>("list_artifacts", { agentId }),
  deleteArtifact: (agentId: AgentId, path: string) => invoke<void>("delete_artifact", { agentId, path }),

  // Preferences: settings.json. Every mutation returns the new state.
  preferences: () => invoke<Preferences>("preferences"),
  /** Set one setting; `null` removes it from the file (back to its default). */
  setPreference: (key: string, value: JsonValue | null) => invoke<Preferences>("set_preference", { key, value }),
  /** Replace the whole file (from the JSON editor). Rejects with a message if it isn't valid JSON. */
  writePreferencesFile: (text: string) => invoke<Preferences>("write_preferences_file", { text }),
  /** The waiting threads that wait on you, by role and addressee: the Dock badge counts only these. */
  setWaitingOnYou: (threadIds: AgentId[]) => invoke<void>("set_waiting_on_you", { threadIds }),

  // Runners (docs/remote-runners.md). Status changes arrive as `runnerStatus` engine events.
  /** Every runner, this computer's first. */
  listRunners: () => invoke<RunnerSummary[]>("list_runners"),
  /** Pairs with a runner; `token` is what `muon-runner pair` printed. Fails if it can't be reached or refuses it. */
  addRunner: (name: string, url: string, token: string) => invoke<RunnerSummary>("add_runner", { name, url, token }),
  /** Its threads leave this desktop (a `deleted` event each) but keep running there. */
  removeRunner: (runnerId: RunnerId) => invoke<void>("remove_runner", { runnerId }),
  runnerStatus: (runnerId: RunnerId) => invoke<RunnerSummary>("runner_status", { runnerId }),
  /** Where new threads run unless told otherwise; `"local"` for this computer. */
  setDefaultRunner: (runnerId: RunnerId) => invoke<void>("set_default_runner", { runnerId }),

  // Shared projects (docs/multiplayer/). Hosts you joined are runners of kind `shared`; their
  // project items arrive as `projectEvent` engine events and in the snapshot's `projectEvents`.
  /** What an invite link says, or that it's a code. Never redeems it. */
  parseInvite: (text: string) => invoke<InvitePreview>("parse_invite", { text }),
  /** The invite link Muon was last opened with, once; null when there's none. Checked, never redeemed. */
  takeJoinLink: () => invoke<string | null>("take_join_link"),
  /** Folders dropped on the Dock icon since last asked; each is taken once. */
  takeOpenedFolders: () => invoke<string[]>("take_opened_folders"),
  /** Redeems an invite (a link, or a code with the host's `address`); answers the code to read out. */
  joinProject: (invite: string, name: string, address: string | null = null) =>
    invoke<JoinStatus>("join_project", { invite, name, address }),
  /** Resolves once the host lets this device in; rejects with why not ("Tobi didn't let you in."). */
  awaitAdmission: (runnerId: RunnerId) => invoke<RunnerSummary>("await_admission", { runnerId }),
  /** What a team's server lists for this device: the projects listed for the team, once it's a member there. */
  teamDirectory: (server: TeamServer) => invoke<TeamDirectory>("team_directory", { server }),
  /** Asks a team's server to let this device into `projectId`, or with null into the server itself; answers the code to read out. */
  requestJoin: (server: TeamServer, projectId: ProjectId | null, name: string) => invoke<JoinStatus>("request_join", { server, projectId, name }),
  /** Signs in to a team's server with the team's identity provider, in the system browser; resolves with the server once it has checked who this is. */
  signInToTeam: (server: TeamServer, sso: TeamSso) => invoke<RunnerSummary>("sign_in_to_team", { server, sso }),
  /** Opens a project on a team's server that a sign-in rule lets this device into at once. */
  openTeamProject: (server: TeamServer, projectId: ProjectId) => invoke<RunnerSummary>("open_team_project", { server, projectId }),
  /** Signs out of a team's server: it forgets this device, and so does this Mac. */
  signOutOfTeam: (runnerId: RunnerId) => invoke<void>("sign_out_of_team", { runnerId }),
  leaveProject: (projectId: ProjectId) => invoke<void>("leave_project", { projectId }),
  /** Your profile for shared projects: the picture people see beside your name. */
  profile: () => invoke<Profile>("profile"),
  /** Makes an image file (base64) your picture: cropped square, made small, and sent to the hosts you're in. */
  setProfilePicture: (data: string) => invoke<Profile>("set_profile_picture", { data }),
  removeProfilePicture: () => invoke<Profile>("remove_profile_picture"),
  /** Where this person is looking, for others in shared projects; no view is idle. `focus` is where their transcript is scrolled to. */
  reportPresence: (view: PresencePlace | null, focus: PresencePlace | null, typing: AgentId | null) =>
    invoke<void>("report_presence", { view, focus, typing }),
  /** Shares one of this Mac's projects; this Mac starts listening if nothing was shared yet. */
  shareProject: (projectId: ProjectId, turns: TurnMode, floor: PermissionMode | null = null, dailyBudget: number | null = null) =>
    invoke<void>("share_project", { projectId, turns, floor, dailyBudget }),
  /** Stops sharing one of this Mac's projects: everyone in it is disconnected and open invites are revoked; members are kept for sharing again. */
  stopSharing: (projectId: ProjectId) => invoke<void>("stop_sharing", { projectId }),
  /** The organizations' team profiles installed extensions add: relays, servers and sharing defaults. */
  listTeams: () => invoke<TeamInfo[]>("list_teams"),
  /** Defaults for setting up `muon-runner`, which `up --profile <id>` applies. */
  listRunnerProfiles: () => invoke<RunnerProfile[]>("list_runner_profiles"),
  /** The addresses invites carry (Tailscale, then relays, then this Mac); before sharing, the ones they would. */
  sharingAddresses: () => invoke<string[]>("sharing_addresses"),
  /** Who could reach this Mac if it shared now: Tailscale, each relay (tried for real), the local network. Takes a few seconds. */
  checkReachability: () => invoke<Reachability>("check_reachability"),
  /** `expiresIn` in milliseconds. */
  createInvite: (projectId: ProjectId, role: Role, label: string, expiresIn: number | null = null, uses: number | null = null) =>
    invoke<CreatedInvite>("create_invite", { projectId, role, label, expiresIn, uses }),
  listMembers: (projectId: ProjectId) => invoke<MemberEntry[]>("list_members", { projectId }),
  listInvites: (projectId: ProjectId) => invoke<InviteSummary[]>("list_invites", { projectId }),
  /** Lets someone in from the waiting room, once their code matched. */
  admit: (device: DeviceId) => invoke<void>("admit", { device }),
  deny: (device: DeviceId) => invoke<void>("deny", { device }),
  setRole: (projectId: ProjectId, member: MemberId, role: Role) => invoke<void>("set_role", { projectId, member, role }),
  removeMember: (projectId: ProjectId, member: MemberId) => invoke<void>("remove_member", { projectId, member }),
  /** Closes a member's sessions now; they stay a member and may reconnect. */
  disconnectMember: (projectId: ProjectId, member: MemberId) => invoke<void>("disconnect_member", { projectId, member }),
  /** Connects again to a shared host that disconnected this device. */
  reconnectRunner: (runnerId: RunnerId) => invoke<void>("reconnect_runner", { runnerId }),
  revokeInvite: (invite: InviteId) => invoke<void>("revoke_invite", { invite }),
  /** Continues someone's paused or waiting turn on your own account. */
  takeOverTurn: (agentId: AgentId, turn: number) => invoke<void>("take_over_turn", { agentId, turn }),
  /** Runs a turn a host offered you, after you said yes. */
  claimOffer: (agentId: AgentId, turn: number, reason: TurnOfferReason) => invoke<void>("claim_offer", { agentId, turn, reason }),
  /** An approver moves a queued turn whose author is away to the end of the queue. */
  moveQueuedToEnd: (agentId: AgentId, messageId: string) => invoke<void>("move_queued_to_end", { agentId, messageId }),
  /** Whether scheduled turns whose person is away run on the host's keys. */
  setAwayRuns: (projectId: ProjectId, awayRuns: AwayRuns) => invoke<void>("set_away_runs", { projectId, awayRuns }),
  /** Lists a shared project for the members of its host, who may then ask to join it, with a one-line description. */
  setProjectListed: (projectId: ProjectId, listed: boolean, description: string | null) =>
    invoke<void>("set_project_listed", { projectId, listed, description }),

  // Settings
  models: () => invoke<ModelInfo[]>("models"),
  settings: () => invoke<Settings>("settings"),
  setDefaults: (defaults: AgentOptions) => invoke<void>("set_defaults", { defaults }),

  // Model providers: built-ins plus ~/.muon/providers/*.json. Broken user files are listed with `error` set.
  providers: () => invoke<ProviderSummary[]>("providers").then((list) => list.map(normalizeProvider)),
  /** An empty key clears it. */
  setProviderKey: (providerId: string, key: string) => invoke<void>("set_provider_key", { providerId, key }),
  /** Sets the command that prints the provider's key (`auth.command`); an empty one removes it. */
  setKeyCommand: (providerId: string, command: string) => invoke<void>("set_key_command", { providerId, command }),
  /** Runs a key command once and resolves to what it printed, masked ("sk-…abcd"); rejects with why it failed. */
  testKeyCommand: (providerId: string, command: string) => invoke<string>("test_key_command", { providerId, command }),
  /** Validates and saves a provider file; rejects with a message naming the bad field. */
  installProvider: (json: string) => invoke<ProviderSummary>("install_provider", { json }).then(normalizeProvider),
  /** Deletes a user file. Removing a user override of a built-in restores the built-in. */
  removeProvider: (id: string) => invoke<void>("remove_provider", { id }),
  /** Re-reads the provider files from disk. */
  reloadProviders: () => invoke<ProviderSummary[]>("reload_providers").then((list) => list.map(normalizeProvider)),
  providersDir: () => invoke<string>("providers_dir"),
  /** An example provider file, for the "Add provider" editor. */
  providerTemplate: () => invoke<string>("provider_template"),
  /** Every model profile (extensions' and the user's own), with what each tier resolves to now. */
  modelProfiles: () => invoke<ModelProfileSummary[]>("model_profiles"),
  /** What providers last said about rate limits and credit. Fresh credit arrives as `providerLimitsChanged`. */
  providerLimits: () => invoke<ProviderLimits[]>("provider_limits"),

  // Extensions (docs/extensions-design.md §18). Changes arrive as `extensionsChanged` engine events.
  /** Installed, dev and bundled extensions, with `projectId`'s overrides and recommendations. */
  extensions: (projectId: ProjectId | null = null) => invoke<ExtensionList>("extensions", { projectId }).then(normalizeExtensionList),
  extensionDetail: (id: string, projectId: ProjectId | null = null) =>
    invoke<ExtensionDetail>("extension_detail", { id, projectId }).then(normalizeExtensionDetail),
  /** What the active extensions add to the UI, for `projectId` or globally. */
  extensionContributions: (projectId: ProjectId | null = null) =>
    invoke<UiContributions>("extension_contributions", { projectId }).then(normalizeContributions),
  /** With `projectId`, sets that project's override instead of the global flag. Applies to new threads. */
  extensionSetEnabled: (id: string, enabled: boolean, projectId: ProjectId | null = null) =>
    invoke<void>("extension_set_enabled", { id, enabled, projectId }),
  /** Refused for bundled extensions. */
  extensionUninstall: (id: string) => invoke<void>("extension_uninstall", { id }),
  /** Links a folder as a development extension, reloaded when it changes. */
  /** Reloads one dev extension, or all with `null`. */
  extensionReload: (id: string | null = null) => invoke<void>("extension_reload", { id }),
  extensionSetSafeMode: (on: boolean) => invoke<void>("extension_set_safe_mode", { on }),
  /** What an install would do, for the consent dialog. */
  extensionPlanInstall: (request: InstallRequest) => invoke<InstallPlan>("extension_plan_install", { request }),
  /** Carries out a plan; progress arrives as `extensionInstallProgress` engine events. */
  extensionInstall: (planId: string) => invoke<ExtensionSummary>("extension_install", { planId }).then(normalizeExtension),
  /** Refetches the indexes; resolves to the extensions that have an update. */
  extensionCheckUpdates: () => invoke<ExtensionSummary[]>("extension_check_updates").then((list) => list.map(normalizeExtension)),
  /** Runs a `shell` command; `commandId` is the command's own id, not qualified. */
  extensionRunCommand: (id: string, commandId: string, agentId: AgentId | null, projectId: ProjectId | null) =>
    invoke<ExtensionCommandOutput>("extension_run_command", { id, commandId, agentId, projectId }),
  /** Sends a `prompt` command to the active thread, or starts a thread with it; resolves to that thread. */
  extensionRunPrompt: (id: string, commandId: string, agentId: AgentId | null, projectId: ProjectId | null) =>
    invoke<AgentId>("extension_run_prompt", { id, commandId, agentId, projectId }),
  /** Sets up a managed runtime (uv) now, e.g. Retry after a failed download; progress arrives as `runtimeSetup` events. */
  setupRuntime: (runtime: string, extensionId: string | null) => invoke<void>("setup_runtime", { runtime, extensionId }),
  extensionApplyPreset: (id: string, presetId: string, projectId: ProjectId) =>
    invoke<void>("extension_apply_preset", { id, presetId, projectId }),
  /** Every MCP server the project's threads get or could get; changes arrive as `mcpServersChanged`. */
  mcpServers: (projectId: ProjectId) => invoke<McpServerStatus[]>("mcp_servers", { projectId }).then((list) => list.map(normalizeMcpServer)),
  /** Approves or denies a server from the project's `.mcp.json`; new threads get an approved server's tools. */
  setMcpServerApproval: (projectId: ProjectId, name: string, approved: boolean) =>
    invoke<void>("set_mcp_server_approval", { projectId, name, approved }),
  /** Adds an MCP server to the project's `.mcp.json` or to every project; secret values go to `config.json` only. */
  addMcpServer: (projectId: ProjectId, add: McpServerAdd) => invoke<void>("add_mcp_server", { projectId, add }),
  /** Answers an agent's `add_mcp_server` call: adds `add` (maybe edited), or cancels with null. */
  resolveMcpServerProposal: (proposalId: string, add: McpServerAdd | null) =>
    invoke<void>("resolve_mcp_server_proposal", { proposalId, add }),
  /** The user-scope `mcpServers` of Claude Code's `~/.claude.json` as written, or null if it has none. */
  claudeCodeMcpServers: () => invoke<JsonValue | null>("claude_code_mcp_servers"),
  /** The project's own hook files and whether each may run. */
  projectHooks: (projectId: ProjectId) => invoke<ProjectHookFileStatus[]>("project_hooks", { projectId }).then((list) => list.map(normalizeHookFile)),
  /** Approves or denies the hooks in one project file, as written now; applies from each agent's next step. */
  setProjectHooksApproval: (projectId: ProjectId, file: string, approved: boolean) =>
    invoke<void>("set_project_hooks_approval", { projectId, file, approved }),

  // Engine calls behind the frame host API; the engine re-checks the extension's permissions.
  extensionStorage: (id: string, op: StorageOp) => invoke<JsonValue>("extension_storage", { id, op }),
  extensionFetch: (id: string, request: FetchRequest) => invoke<FetchResponse>("extension_fetch", { id, request }),
  extensionShell: (id: string, agentId: AgentId, command: string) =>
    invoke<ExtensionCommandOutput>("extension_shell", { id, agentId, command }),
  extensionWriteFile: (id: string, agentId: AgentId, path: string, text: string) =>
    invoke<void>("extension_write_file", { id, agentId, path, text }),
  extensionListFiles: (id: string, agentId: AgentId) => invoke<string[]>("extension_list_files", { id, agentId }),
  extensionReadFile: (id: string, agentId: AgentId, path: string) =>
    invoke<string>("extension_read_file", { id, agentId, path }),
  /** The extension's own settings, or any with settings:write. */
  extensionSetting: (id: string, key: string) => invoke<JsonValue>("extension_setting", { id, key }),
  /** `null` puts the setting back to its default. */
  extensionSetSetting: (id: string, key: string, value: JsonValue) =>
    invoke<void>("extension_set_setting", { id, key, value }),
  /** Agent calls that act through the engine; resolves to the call's result (an id, tasks or null). */
  extensionAgents: (id: string, call: ExtensionAgentCall) => invoke<JsonValue>("extension_agents", { id, call }),
  /** The open projects an extension is on in; frames see only those projects' agents. */
  extensionProjects: (id: string) => invoke<ProjectId[]>("extension_projects", { id }),
  /** Replaces the code hooks an extension's `main` page registered. */
  extensionSetCodeHooks: (id: string, hooks: CodeHookRegistration[]) =>
    invoke<void>("extension_set_code_hooks", { id, hooks }),
  /** Answers an `extensionHookCall` engine event; `null` when the handler failed or timed out. */
  extensionHookResult: (callId: string, output: HookOutput | null) =>
    invoke<void>("extension_hook_result", { callId, output }),

  // Marketplace sources (the `extensions.marketplaces` setting) and search.
  marketplaces: () => invoke<MarketplaceSourceSummary[]>("extensions_marketplaces"),
  /**
   * Fetches and validates the source's index and saves it disabled; show the trust prompt from the
   * summary, then `setMarketplaceEnabled(id, true)` to trust it or `removeMarketplace(id)` to cancel.
   */
  addMarketplace: (url: string) => invoke<MarketplaceSourceSummary>("add_marketplace", { url }),
  removeMarketplace: (id: string) => invoke<void>("remove_marketplace", { id }),
  setMarketplaceEnabled: (id: string, enabled: boolean) => invoke<void>("set_marketplace_enabled", { id, enabled }),
  marketplaceSearch: (query: MarketplaceQuery) => invoke<MarketplaceResults>("marketplace_search", { query }),
  /** `source` null: the first enabled source that lists `id`. */
  marketplaceDetail: (id: string, source: string | null = null) =>
    invoke<MarketplaceDetail>("marketplace_detail", { id, source }),
  /** Rates an extension 1–5 stars on its install source (or `source`, where it was rated before); returns the new summary. */
  rateExtension: (id: string, stars: number, source: string | null = null) =>
    invoke<MarketplaceRating>("rate_extension", { id, source, stars }),
  /** The stars this install gave an extension; null when it hasn't rated it. */
  myRating: (id: string, source: string | null = null) => invoke<number | null>("my_rating", { id, source }),

  // External agents (docs/external-agents.md)
  /** Agents that can be @-mentioned in `projectId`'s threads (or anywhere, with null). */
  externalAgents: (projectId: ProjectId | null = null) => invoke<ExternalAgentSummary[]>("external_agents", { projectId }).then((list) => list.map(normalizeExternalAgent)),
  /** Stops sharing the thread with a participant; mentioning it again asks again. */
  removeParticipant: (agentId: AgentId, participantId: string) =>
    invoke<void>("remove_participant", { agentId, participantId }),
  /** Saves an external agent's bearer token in config.json; null forgets it. */
  setExternalAgentToken: (id: string, token: string | null) => invoke<void>("set_external_agent_token", { id, token }),
  /** Finds the agent at a base, endpoint or card URL and reads its card, before it's added. */
  discoverExternalAgent: (url: string) => invoke<DiscoveredAgent>("discover_external_agent", { url }),
  /** Adds a discovered agent as `~/.muon/agents/<id>.json`; returns its id. */
  addExternalAgent: (cardUrl: string, id: string, name: string) => invoke<string>("add_external_agent", { cardUrl, id, name }),
  /** Reads an agent's card again now, whatever its caching headers say. */
  refreshExternalAgentCard: (id: string) => invoke<void>("refresh_external_agent_card", { id }),
  /** Use the endpoint the agent's card moved to (`AgentCardInfo.movedEndpoint`). */
  acceptExternalAgentEndpoint: (id: string) => invoke<void>("accept_external_agent_endpoint", { id }),
  /** Answers a file request; `glob` replaces the suggested one for `allowAlways`. */
  resolveExternalFiles: (requestId: string, decision: FileShareDecision, glob: string | null = null) =>
    invoke<void>("resolve_external_files", { requestId, decision, glob }),
  /** Sets an agent's file access in a project and its "Always allow" globs; null and none follow its declaration. */
  setExternalFileAccess: (projectId: ProjectId, agentId: string, access: FileAccess | null, allow: string[]) =>
    invoke<void>("set_external_file_access", { projectId, agentId, access, allow }),
  /** May the thread's agent ask this external agent on its own in the project; null follows its declaration. */
  setExternalAgentContact: (projectId: ProjectId, agentId: string, contact: AgentContact | null) =>
    invoke<void>("set_external_agent_contact", { projectId, agentId, contact }),
};
