// Mirror of crates/muon-core/src/protocol.rs. Keep the two in sync.

export type AgentId = string;

/**
 * Paths starting with this prefix are session artifacts: files kept with the
 * thread (outside the worktree), never committed. Show them as ephemeral.
 */
export const ARTIFACT_PREFIX = "artifact:";

export function isArtifactPath(path: string): boolean {
  return path.startsWith(ARTIFACT_PREFIX);
}
export type ProjectId = string;

export interface Envelope {
  seq: number;
  agentId: AgentId;
  at: number;
  /** Who caused it, when that was a person on a runner (their client id); absent for the local user. */
  by?: string;
  event: AgentEvent;
}

/**
 * The history the UI starts from, and the last seq the engine handed out when it was taken. It
 * can exceed every event's own seq (merged streaming deltas keep their first), so live events at
 * or below it are already in `events`.
 */
export interface Snapshot {
  events: Envelope[];
  lastSeq: number;
}

export type AgentEvent =
  | { type: "spawned"; agent: AgentInfo }
  | { type: "status"; status: AgentStatus; activity: string | null }
  | { type: "configured"; options: AgentOptions }
  /** `attachments` is absent when there are none. */
  | { type: "userMessage"; turn: number; text: string; attachments?: Attachment[] }
  | { type: "thinkingDelta"; text: string }
  | { type: "textDelta"; text: string }
  | { type: "toolStarted"; call: ToolCall }
  | { type: "toolFinished"; result: ToolResult }
  /** The text just streamed cites these pages (from a provider's web search). */
  | { type: "cited"; sources: WebSource[] }
  | { type: "permissionRequested"; request: PermissionRequest }
  | { type: "permissionResolved"; requestId: string; decision: PermissionDecision }
  | { type: "usage"; usage: Usage }
  | { type: "checkpoint"; turn: number; sha: string }
  | { type: "notice"; message: string }
  /** The agent's turn was cut off when Muon closed; recorded once, at the next launch. A thread offers Resume from it. */
  | { type: "turnInterrupted"; message: string }
  /** A model call failed and is tried again at `retryAt`; one notice per step, updated in place. `offline`: waiting for the network. */
  | { type: "retrying"; message: string; retryAt: number; offline: boolean }
  /** The reply broke off and is requested again: drop the step's streamed `discarded` parts (its last ones, oldest first). */
  | { type: "stepRestarted"; reason: string; discarded: StreamedPart[] }
  /** A notice that the project has MCP servers or hook files waiting for approval; links to the project overview. */
  | { type: "approvalsPending"; message: string }
  /** The thread and everything under it were deleted (sent once, never replayed). */
  | { type: "deleted" }
  /** A note the agent reads at its next step (e.g. the user talked to its subagent). Engine bookkeeping; not shown. */
  | { type: "noteLeft"; note: string }
  /** The agent read the notes left for it. */
  | { type: "notesRead" }
  /** An agent showed a widget, or updated one (same id, higher version). */
  | { type: "widgetShown"; widget: Widget }
  /** The user submitted a widget's inputs. */
  | { type: "widgetSubmitted"; widgetId: string; values: Record<string, JsonValue> }
  /** A widget button's `run` command finished. */
  | { type: "widgetCommandRan"; widgetId: string; command: string; ok: boolean; summary: string }
  /** A widget is gone: the user dismissed it from the pinned bar, or its agent removed it. */
  | { type: "widgetDismissed"; widgetId: string }
  /**
   * The user sent a message while the agent was working. `steer`: delivered at its next
   * step; `queue`: delivered as a new turn once the current one ends.
   */
  | { type: "messageQueued"; messageId: string; text: string; mode: MessageMode; attachments?: Attachment[] }
  /** A queued message reached the agent (a `userMessage` follows). */
  | { type: "messageDelivered"; messageId: string }
  /** The user withdrew a queued message before it was delivered. */
  | { type: "messageCancelled"; messageId: string }
  /** The agent asked the user multiple-choice questions and waits (status "waiting") for answers. */
  | { type: "questionAsked"; request: QuestionRequest }
  /** Answered, or skipped (`answers: null`). */
  | { type: "questionAnswered"; requestId: string; answers: QuestionAnswer[] | null }
  /** A thread was pinned or unpinned. Pinned threads stay on top and are never auto-archived. */
  | { type: "artifactDeleted"; path: string }
  /** A conversation about one file started (or continued) in this thread. */
  | { type: "fileFocused"; path: string }
  /** The user discarded a file's changes, restoring it to where the thread started. */
  | { type: "fileDiscarded"; path: string }
  | { type: "pinned"; pinned: boolean }
  /** A thread got a new title: named by a model (`automatic`), or renamed by the user, which stops automatic titles. */
  | { type: "retitled"; title: string; automatic: boolean }
  /**
   * A thread moved to Done (archived) or back. `automatic` when it was archived for
   * inactivity. Archiving may remove its worktree folder; the branch stays.
   */
  | { type: "archived"; archived: boolean; automatic: boolean }
  /** A thread moved into one of its project's folders, or out to the top level (null). Sidebar only. */
  | { type: "movedToFolder"; folderId: string | null }
  /** Earlier context was summarized to stay within the context window. */
  | {
      type: "compacted";
      summary: string | null;
      /** Why now; absent from older events. */
      reason?: CompactionReason;
      /** Old tool outputs cleared from what the model sees; absent when none. */
      clearedOutputs?: number;
      /** About how many prompt tokens it saved, when known. */
      savedTokens?: number;
    }
  /** How full the agent's context is; the latest one is current. */
  | { type: "contextUsed"; context: ContextUsage }
  /** The agent's task list after an edit by it or the user: the whole list, in order. */
  | { type: "tasksChanged"; tasks: Task[]; by: TaskEditor }
  /** The agent folded a run of its earlier tool calls, `fromCallId` through `toCallId`, into one line. Display only. */
  | { type: "stepsCollapsed"; fromCallId: string; toCallId: string; summary: string }
  /**
   * A hook ran for this agent. Show a line when it blocked, denied, allowed, rewrote or added context.
   * `extensionId` is null for project hooks; `ok: false` means it failed, which never blocks.
   */
  | {
      type: "hookRan";
      extensionId: string | null;
      event: HookEvent;
      ok: boolean;
      decision: HookDecision | null;
      reason: string | null;
      rewrote: boolean;
      addedContext: boolean;
      ms: number;
    }
  /** A command the agent ran started, found a listening port, or ended. The whole record each time. */
  | { type: "processUpdated"; process: ProcessInfo }
  /** The user agreed to share the thread with an external agent (docs/external-agents.md). */
  | { type: "participantJoined"; participant: Participant }
  /** The user stopped sharing the thread with a participant. */
  | { type: "participantLeft"; participantId: string }
  /** A user message that went only to external participants (`to`), not to the thread's agent. */
  | { type: "mentionSent"; messageId: string; text: string; to: string[]; attachments?: Attachment[] }
  /** An external participant began replying; its text streams as the engine event `externalDelta`. */
  | {
      type: "externalReplyStarted";
      messageId: string;
      participantId: string;
      /** `agent`: the thread's agent (or a subagent) asked with `ask_external_agent` (docs/external-agents.md §9). */
      initiatedBy?: Initiator;
      question?: AgentQuestion;
    }
  /** An external participant's reply, whole. */
  | {
      type: "externalMessage";
      messageId: string;
      participantId: string;
      text: string;
      status: ExternalReplyStatus;
      error: string | null;
      contextId?: string;
      taskId?: string;
      /** Files it sent, saved as thread artifacts. */
      files?: ReceivedFile[];
      initiatedBy?: Initiator;
    }
  /** Muon asks before sending files to an external agent (docs/external-agents.md §8). */
  | { type: "externalFilesRequested"; messageId: string; request: FileShareRequest }
  | { type: "externalFilesResolved"; messageId: string; requestId: string; decision: FileShareDecision; rule?: string }
  /** Files that went to an external agent with a message (paths only), and those held back. */
  | { type: "externalFilesSent"; messageId: string; participantId: string; files: SharedFile[]; skipped?: SkippedFile[] }
  /** This thread is scheduled: it waits for its trigger before running its prompt (docs/scheduled-threads.md). */
  | { type: "scheduled"; schedule: Schedule }
  /** The schedule was edited, unblocked, or lost a deleted dependency. The whole schedule. */
  | { type: "scheduleChanged"; schedule: Schedule }
  /** A dependency failed or was stopped, or its time passed long ago: it waits for the user. */
  | { type: "scheduleBlocked"; reason: string }
  /** The trigger was met (or the user ran it now) and the thread started, e.g. "UI refactor finished". */
  | { type: "scheduleFired"; reason: string }
  /** The agent proposed a scheduled thread; the user confirms, edits or cancels it. */
  | { type: "scheduleProposed"; proposal: ScheduleProposal }
  /** The user answered a proposal: the thread it created, or null if cancelled. */
  | { type: "scheduleProposalResolved"; proposalId: string; threadId: AgentId | null }
  /** The thread's agent set a reminder, or it changed: blocked, unblocked, or a deleted thread dropped. The whole reminder. */
  | { type: "reminderSet"; reminder: Reminder }
  /** A reminder's trigger was met: the user is notified with its message, and nothing runs. */
  | { type: "reminderFired"; reminderId: string; message: string; reason: string }
  /** The user cancelled a reminder before it fired. */
  | { type: "reminderCancelled"; reminderId: string }
  /** The agent proposed adding an MCP server (`add_mcp_server`); the user adds it, edits it first, or cancels. */
  | { type: "mcpServerProposed"; proposal: McpServerProposal }
  /** The user answered: the name the server was added under, or null if cancelled. */
  | { type: "mcpServerProposalResolved"; proposalId: string; addedAs: string | null }
  | { type: "finished"; outcome: Outcome };

export interface AgentInfo {
  id: AgentId;
  parentId: AgentId | null;
  rootId: AgentId;
  projectId: ProjectId;
  kind: AgentKind;
  title: string;
  color: number;
  options: AgentOptions;
  cwd: string;
  branch: string | null;
  forkedFrom: { agentId: AgentId; turn: number } | null;
  createdAt: number;
  /** A context agent updating the document from recent changes, rather than building it. */
  updatesContext?: boolean;
  /** The runner the thread runs on (docs/remote-runners.md); absent for this computer. */
  runner?: RunnerId;
}

/** `context` agents build a project's context document (read-only). */
export type AgentKind = "thread" | "subagent" | "fork" | "context";

export type AgentStatus =
  | "thinking"
  | "working"
  | "waiting"
  | "idle"
  | "done"
  | "failed"
  | "cancelled"
  | "interrupted";

export const ACTIVE_STATUSES: ReadonlySet<AgentStatus> = new Set(["thinking", "working", "waiting"]);

export interface AgentOptions {
  model: string;
  effort: Effort;
  mode: PermissionMode;
}

export type Effort = "low" | "medium" | "high" | "xhigh" | "max";
export type PermissionMode = "ask" | "autoEdit" | "fullAuto";

/** A run of streamed text or thinking; `length` in UTF-16 code units (JS string length). */
export interface StreamedPart {
  kind: "text" | "thinking";
  length: number;
}

export interface ToolCall {
  id: string;
  name: string;
  title: string;
  detail: string | null;
  childAgentId: AgentId | null;
}

export interface ToolResult {
  callId: string;
  ok: boolean;
  summary: string;
  output: string;
  /** Set for file edits, so the transcript can show the change inline. */
  patch: Patch | null;
  /** Image files (worktree-relative) the call produced or read: screenshots, generated assets. */
  images: string[];
  /** Pages the call found or read, e.g. a web search's results. Absent when none. */
  links?: WebSource[];
}

/** A web page an agent drew on: a search result, a page it read, a citation. */
export interface WebSource {
  url: string;
  title?: string;
}

export interface Patch {
  path: string;
  /** Text before the edit (the replaced snippet, or the old file). Empty for new files. */
  before: string;
  after: string;
}

export interface PermissionRequest {
  id: string;
  tool: string;
  title: string;
  detail: string | null;
  suggestedRule: string | null;
  /** The rule allows a build or test, which runs project code the agent can change. */
  ruleRunsProjectCode?: boolean;
  /** Set when an agent wants to ask an external agent (docs/external-agents.md §9). */
  externalAsk?: ExternalAskRequest;
}

export interface QuestionRequest {
  id: string;
  questions: Question[];
}

export interface Question {
  question: string;
  /** A 1-3 word label, e.g. "Database". */
  header: string | null;
  options: QuestionOption[];
  multiSelect: boolean;
}

export interface QuestionOption {
  label: string;
  description: string | null;
}

export interface QuestionAnswer {
  question: string;
  /** Labels of the chosen options. */
  selected: string[];
  /** The user's own answer, instead of or alongside the options. */
  other: string | null;
}

export type PermissionDecision = "allowOnce" | "allowAlways" | "deny";

/** Why earlier context was compacted. */
export type CompactionReason = "threshold" | "turnStart" | "idle" | "phaseDone";

/** How full an agent's context is, for the model it runs on. */
export interface ContextUsage {
  model: string;
  /** The prompt's size now: the last reply's reported prompt plus an estimate of what was added since. */
  promptTokens: number;
  /** The part of the last request's prompt read from the cache. */
  cachedTokens: number;
  /** Output tokens of the current turn so far. */
  turnOutputTokens: number;
  /** null when the model doesn't report it. */
  contextWindow: number | null;
  maxOutputTokens: number | null;
  /** The prompt size compaction happens at (the setting, capped at 80% of the window). */
  compactAt: number;
}

export interface Usage {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
}

export type Outcome =
  | { kind: "done"; summary: string }
  | { kind: "failed"; error: string }
  | { kind: "cancelled" };

export interface Project {
  id: ProjectId;
  name: string;
  path: string;
  isGit: boolean;
  /** The model for new threads in this project, as `provider:model`. Absent: the global default. */
  defaultModel?: string;
}

/** A project Muon created from a prompt, and the thread it started on it. */
export interface NewProject {
  project: Project;
  threadId: AgentId;
}

export interface ModelInfo {
  /** `<providerId>:<modelId>`. Stored bare ids (old Anthropic ones) still resolve. */
  id: string;
  label: string;
  /** The provider's display name. */
  provider: string;
  providerId: string;
  /** Empty for models listed live from the provider's API. */
  note: string;
  /** Its provider has a key (or needs none). */
  available: boolean;
  contextWindow: number | null;
  pricing: ModelPricing | null;
}

/** USD per million tokens; null where the provider doesn't say. */
export interface ModelPricing {
  input: number | null;
  output: number | null;
  cacheRead: number | null;
  cacheWrite: number | null;
}

/** One rate limit, as the provider's last reply reported it. */
export interface RateLimit {
  /** From the provider file, e.g. "Tokens". */
  name: string;
  limit: number | null;
  remaining: number | null;
  /** Unix ms. */
  resetsAt: number | null;
}

/** The credit a provider's key has, in USD. null means the provider doesn't say. */
export interface Balance {
  remaining: number | null;
  limit: number | null;
  used: number | null;
}

/** What a provider last said about the room that is left. */
export interface ProviderLimits {
  providerId: string;
  /** From the headers of the latest reply; empty until one arrives. */
  rateLimits: RateLimit[];
  /** When that reply arrived. */
  rateLimitsAt: number | null;
  balance: Balance | null;
  balanceAt: number | null;
  /** Why the latest balance request failed. */
  balanceError: string | null;
}

/** Engine-wide news that isn't about any agent (`muon://engine-event`). Never persisted. */
export type EngineEvent =
  | { type: "modelsChanged"; providers: ProviderSummary[]; models: ModelInfo[] }
  /** Installed set, enablement or a dev extension changed: refetch. Frames reload when `generation` moves. */
  | { type: "extensionsChanged"; generation: number }
  /** A provider reported new rate limits or credit. */
  | { type: "providerLimitsChanged"; limits: ProviderLimits }
  /** Progress of `extensionInstall`; `error` is set when `phase` is "failed". */
  | {
      type: "extensionInstallProgress";
      planId: string;
      phase: InstallPhase;
      received: number;
      total: number;
      error: string | null;
    }
  /** A contribution failed at runtime; also in the extension's `runtimeProblems`. */
  | { type: "extensionProblem"; id: string; message: string }
  /** A project's MCP servers started, stopped, failed or were approved: refetch `api.mcpServers`. */
  | { type: "mcpServersChanged"; projectId: ProjectId }
  /** Marketplace sources were added, removed, toggled or refetched. */
  | { type: "marketplacesChanged"; sources: MarketplaceSourceSummary[] }
  /** Run a code hook in the extension's `main` page, then answer with `api.extensionHookResult`. */
  | { type: "extensionHookCall"; callId: string; extensionId: string; registrationId: string; input: HookInput }
  /**
   * New output from a tracked process, batched (~50 ms). `offset..end` are byte offsets into everything
   * it printed: skip chunks ending at or before what a view has, reload on a gap.
   */
  | { type: "processOutput"; processId: ProcessId; threadId: AgentId; offset: number; end: number; text: string }
  /** A project's thread folders changed: the whole list, in no particular order. */
  | { type: "foldersChanged"; projectId: ProjectId; folders: ThreadFolder[] }
  /** More of an external participant's reply; with `replace`, `text` is the whole reply so far. */
  | { type: "externalDelta"; threadId: AgentId; messageId: string; text: string; replace: boolean }
  /**
   * Muon is setting up a runtime it manages (uv) because an extension needs it. `failed` is also
   * one of the extension's runtime problems; `api.setupRuntime` retries.
   */
  | {
      type: "runtimeSetup";
      runtime: string;
      extensionId: string | null;
      phase: RuntimeSetupPhase;
      received: number;
      /** 0 when unknown. */
      total: number;
      error: string | null;
    }
  /** A runner's connection changed (docs/remote-runners.md §4). */
  | { type: "runnerStatus"; runner: RunnerSummary };

export type RuntimeSetupPhase = "downloading" | "ready" | "failed";

// ---- Runners (docs/remote-runners.md) ----------------------------------------

/** `"local"` for this computer, or an id from `runners.list`. */
export type RunnerId = string;
export const LOCAL_RUNNER: RunnerId = "local";

export interface RunnerSummary {
  id: RunnerId;
  name: string;
  /** Empty for the local runner. */
  url: string;
  local: boolean;
  /** New threads go here unless told otherwise. */
  isDefault: boolean;
  state: RunnerState;
  /** Why it's unreachable or refused us. */
  error?: string;
}

/** `authFailed`: the runner refused the token; it's retried only once re-added. */
export type RunnerState = "connected" | "connecting" | "unreachable" | "authFailed";

// ---- Model providers (~/.muon/providers/<id>.json) ---------------------------

/** The wire protocol a provider speaks. */
export type ProviderApi = "anthropic-messages" | "openai-responses" | "openai-chat" | "gemini" | "bedrock";

/** Where a provider's key comes from: the keychain, an environment variable, nowhere, or not needed (local). */
export type KeyStatus = "saved" | "env" | "missing" | "notNeeded";

export interface ProviderSummary {
  id: string;
  name: string;
  api: ProviderApi;
  /** Ships with Muon. A user file with the same id overrides it. */
  builtIn: boolean;
  /** The user's JSON file, or null for a built-in. */
  path: string | null;
  keyStatus: KeyStatus;
  /** The environment variable the key is read from, e.g. "OPENAI_API_KEY". */
  keyEnv: string | null;
  /** Why a user file couldn't be loaded; such a provider has no models. */
  error: string | null;
  models: ModelInfo[];
  /** The extension that contributes it; null for core and user providers. */
  extensionId: string | null;
}

/** A model profile for the picker, with the model each tier resolves to now (docs/model-routing.md). */
export interface ModelProfileSummary {
  /** `<extensionId>/<profileId>`, or `user/<id>` for the user's own: the value of `agent.modelProfile`. */
  id: string;
  title: string;
  description: string;
  frontier: ProfileTierChoice;
  standard: ProfileTierChoice;
  fast: ProfileTierChoice;
}

export interface ProfileTierChoice {
  /** Qualified. Null when none of the tier's entries resolves now, so the thread's own provider serves it. */
  model: string | null;
  /** Providers the tier names that have no key, when none resolves. */
  needsKeys: string[];
}

export interface ChangedFile {
  path: string;
  status: "added" | "modified" | "deleted" | "renamed";
  additions: number;
  deletions: number;
}

export interface FileVersions {
  path: string;
  original: string;
  modified: string;
}

/** A folder in the threads sidebar. Nests through `parentId`; `order` sorts it among its siblings. */
export interface ThreadFolder {
  id: string;
  name: string;
  parentId: string | null;
  order: number;
}

/** Outcome of an on-demand auto-group pass on a project's threads. */
export interface AutoGroupResult {
  moved: number;
  foldersCreated: number;
}

/** What every agent in a project knows about it up front. Built by a `context` agent, editable. */
export interface ProjectContext {
  text: string;
  updatedAt: number;
  /** The agent that last built it; null when the user wrote it. */
  agentId: AgentId | null;
  /** The project commit it describes. */
  baseSha: string | null;
  /** Why it was last updated automatically, fitting "Updated after …": "merging `muon/fix-tabs`". */
  reason: string | null;
}

export interface ArtifactFile {
  /** Always starts with ARTIFACT_PREFIX, e.g. "artifact:plan.md". */
  path: string;
  bytes: number;
  modifiedAt: number;
}

export interface SearchHit {
  path: string;
  line: number;
  text: string;
}

export interface SearchOptions {
  regex: boolean;
  caseSensitive: boolean;
}

// ---- Preferences (~/.muon/settings.json) -----------------------------------

export type JsonValue = string | number | boolean | null | JsonValue[] | { [key: string]: JsonValue };

export type SettingKind =
  | { type: "boolean" }
  | { type: "integer"; min: number | null; max: number | null }
  | { type: "number"; min: number | null; max: number | null }
  | { type: "string"; multiline: boolean }
  /** `open`: any value is accepted; the options are suggestions. */
  | { type: "enum"; options: { value: string; label: string; description: string }[]; open?: boolean }
  | { type: "stringList" }
  /** Structured JSON the engine checks (e.g. `extensions.marketplaces`); edited in settings.json or its own view. */
  | { type: "json" };

/** One setting, defined once in the engine (crates/muon-core/src/preferences.rs). */
export interface SettingSpec {
  /** Dotted key as written in settings.json, e.g. "agent.defaultMode". */
  key: string;
  category: string;
  title: string;
  description: string;
  kind: SettingKind;
  default: JsonValue;
  /** Who applies it: the engine, or the UI. */
  appliesTo: "engine" | "ui";
  /** The extension that declares it (its `category` is then the extension's name); null for core settings. */
  extensionId: string | null;
}

export interface Preferences {
  /** Absolute path of settings.json. */
  path: string;
  /** The file's raw text, for the JSON editor. */
  text: string;
  /** Effective value of every known setting (file value, else default). */
  values: Record<string, JsonValue>;
  specs: SettingSpec[];
  /** Ignored entries in the file (unknown keys, wrong types), as readable messages. */
  problems: string[];
}

export interface Settings {
  /** The default model's provider is usable (has a key, or needs none). */
  hasApiKey: boolean;
  defaults: AgentOptions;
  /** The user has confirmed their defaults (first-run onboarding is done). */
  onboarded: boolean;
}

// ---- Messages sent while an agent works ------------------------------------

export type MessageMode = "steer" | "queue";

// ---- Attachments ----------------------------------------------------------

/** A file attached to a message, as sent to the engine. */
export interface AttachmentUpload {
  name: string;
  /** The file, base64. Saved unchanged. */
  data: string;
  /**
   * Images only: the copy the model sees, base64, fitted to its limits (long edge ≤ 2000 px,
   * ≤ 5 MB of base64). An image without one is attached as a plain file.
   */
  modelImage: string | null;
}

/** A file attached to a user message, saved with the thread's artifacts. */
export interface Attachment {
  /** The file's name as the user attached it. */
  name: string;
  /** Where it was saved, e.g. "artifact:attachments/logo.png". */
  path: string;
  kind: AttachmentKind;
  bytes: number;
}

/** `file`: anything else; the model is only told where it was saved. */
export type AttachmentKind = "image" | "pdf" | "text" | "file";

// ---- Widgets ----------------------------------------------------------------
// Mirror of the widget types in crates/muon-core/src/protocol.rs. Agents show them
// with the `show_widget` tool; field names are identical for the model and the UI.

export interface Widget {
  id: string;
  title: string | null;
  /** Shown in the thread's pinned bar instead of the transcript. */
  pinned: boolean;
  /** The agent is waiting for the user to submit it. */
  waiting: boolean;
  body: WidgetNode[];
  /** Increases with every update of the same widget. */
  version: number;
}

export type WidgetSize = "sm" | "md" | "lg";
export type WidgetTone = "default" | "muted" | "success" | "warning" | "danger";
export type ButtonStyle = "primary" | "secondary" | "ghost";

export interface WidgetChoiceOption {
  label: string;
  description: string | null;
}

export type WidgetNode =
  | { type: "row"; gap: WidgetSize | null; children: WidgetNode[] }
  | { type: "column"; gap: WidgetSize | null; children: WidgetNode[] }
  | { type: "card"; title: string | null; children: WidgetNode[] }
  | { type: "divider" }
  | { type: "text"; text: string; size: WidgetSize | null; tone: WidgetTone | null }
  | { type: "stat"; label: string; value: string; change: string | null }
  | { type: "badge"; text: string; tone: WidgetTone | null }
  | { type: "list"; items: string[]; ordered: boolean | null }
  | { type: "table"; columns: string[]; rows: string[][] }
  | { type: "code"; text: string; language: string | null }
  /** `value` is 0 to 1. */
  | { type: "progress"; value: number; label: string | null }
  /** `src`: a worktree path, an `artifact:` path, or an http(s) URL. */
  | { type: "image"; src: string; alt: string | null }
  /** A live view of a URL, HTML file or HTML artifact. */
  | { type: "preview"; target: string; height: number | null }
  | { type: "choice"; id: string; label: string | null; options: WidgetChoiceOption[]; multiple: boolean | null; value: string[] | null }
  | { type: "toggle"; id: string; label: string; value: boolean | null }
  | { type: "slider"; id: string; label: string; min: number; max: number; step: number | null; value: number | null; unit: string | null }
  | { type: "select"; id: string; label: string; options: string[]; value: string | null }
  | { type: "text_input"; id: string; label: string; placeholder: string | null; multiline: boolean | null; value: string | null }
  | { type: "button"; label: string; style: ButtonStyle | null; icon: string | null; action: WidgetAction };

export type WidgetAction =
  | { kind: "open_url"; url: string }
  | { kind: "open_file"; path: string; line: number | null }
  | { kind: "open_artifact"; path: string }
  /** Runs in the thread's worktree, under the user's permission mode. */
  | { kind: "run"; command: string }
  | { kind: "copy"; text: string }
  /** Sends `message` to the agent as if the user typed it. */
  | { kind: "send"; message: string }
  /** Sends the widget's current input values to the agent. */
  | { kind: "submit" };

// ---- Tasks -----------------------------------------------------------------
// Each agent's own plan (the `tasks` tool), editable by the user too.

/** Small numbers, unique within one agent's list. */
export type TaskId = number;

export type TaskStatus = "pending" | "in_progress" | "done" | "blocked" | "cancelled";

export interface Task {
  id: TaskId;
  title: string;
  detail: string | null;
  status: TaskStatus;
  /** The outcome, or what it's blocked on. */
  note: string | null;
}

export type TaskEditor = "user" | "agent";

/** One edit to a task list. A batch applies in order, all or nothing. */
export type TaskOp =
  /** Replaces the whole list; ids start again from 1. */
  | { op: "set"; tasks: { title: string; detail?: string; status?: TaskStatus; note?: string }[] }
  /** Adds at the end, or before `before`. */
  | { op: "add"; title: string; detail?: string; status?: TaskStatus; before?: TaskId }
  /** An empty `detail` or `note` clears it. */
  | { op: "update"; id: TaskId; title?: string; detail?: string; status?: TaskStatus; note?: string }
  | { op: "remove"; id: TaskId }
  /** Moves before `before`, or to the end. */
  | { op: "move"; id: TaskId; before?: TaskId };

// ---- Extensions --------------------------------------------------------------
// docs/extensions-design.md; §18 lists the contract as built. Extension ids are
// `publisher.name`. Qualified contribution ids: `<extensionId>.<id>` for commands,
// `<extensionId>/<id>` for themes and writing styles (the values settings store).

/** Where an installed extension came from. */
export type ExtensionSource =
  /** Ships inside the app; the id starts with `muon.`. */
  | { kind: "bundled" }
  /** Updates are checked against this source only. `url` is the source's URL at install time. */
  | { kind: "marketplace"; sourceId: string; url: string; sha256: string }
  | { kind: "file"; path: string; sha256: string }
  /** Copied from a folder: a Muon extension, or a converted Claude Code plugin. */
  | { kind: "folder"; path: string }
  /** A linked development folder, reloaded whenever it changes. */
  | { kind: "dev"; path: string }
  /** Written and kept by Muon: `user.mcp`, the MCP servers the user added for all projects. */
  | { kind: "managed" };

export type ExtensionStatus = "active" | "disabled" | "error" | "incompatible" | "missing";

export interface RuntimeProblem {
  at: number;
  /** e.g. "mcpServers.fetch" or "panels.meter". */
  contribution: string;
  message: string;
}

export interface ExtensionSummary {
  id: string;
  version: string;
  displayName: string;
  description: string;
  /** "lucide:<name>", or the icon file as a data: URL. */
  icon: string | null;
  categories: string[];
  source: ExtensionSource;
  status: ExtensionStatus;
  enabledGlobally: boolean;
  /** The asked-about project's override, if any. */
  projectOverride: "enabled" | "disabled" | null;
  /** Load errors, each naming the field. */
  problems: string[];
  /** The last 20 runtime failures, oldest first. */
  runtimeProblems: RuntimeProblem[];
  /** `newPermissions` non-empty means the update needs consent. */
  update: { version: string; newPermissions: string[] } | null;
  /** When a dev extension was last (re)loaded; null for other sources. */
  reloadedAt: number | null;
  /** A dev extension's capability ids the user hasn't approved; it's off until they are. */
  pendingPermissions: string[];
  /** The kinds of contribution it makes, by manifest `contributes` key ("externalAgents", "themes", …). */
  contributes: string[];
  /** Set while one of its guard hooks can't run, until one runs again. */
  guardOff: GuardOff | null;
}

/** Why an extension's guard hooks (`failClosed`) can't run; meanwhile the calls they guard are blocked. */
export interface GuardOff {
  /** Short, for a one-line notice: "node isn't installed". */
  reason: string;
  /** The managed runtime that would fix it (`setupRuntime`), if any. */
  runtime: string | null;
}

/** Everything the Extensions view lists, for one project or none. */
export interface ExtensionList {
  generation: number;
  /** Only bundled extensions are loaded. */
  safeMode: boolean;
  /** Installed, dev and bundled, sorted by display name. */
  extensions: ExtensionSummary[];
  /** Ids the project's `.muon/extensions.json` recommends, installed or not. */
  recommended: string[];
}

/** How far a capability reaches. Every group but "low" is high risk and gets the trust notice. */
export type CapabilityGroup =
  /** Can change what agents do: hooks that block, rewrite or auto-approve; skills and instructions. */
  | "agents"
  /** Can run code on your computer: command hooks, MCP servers, shell. */
  | "code"
  /** Can read or send your data: transcripts, files, network origins. */
  | "data"
  /** Can change Muon: agents:control, settings:write. */
  | "muon"
  | "low";

/** One thing an extension can do, in plain words. */
export interface Capability {
  /** The permission id it comes from, e.g. "mcp:fetch#<hash>", "hooks:PreToolUse", "network:https://api.acme.dev". */
  id: string;
  group: CapabilityGroup;
  text: string;
  /** Exact command lines, matchers or hosts. */
  detail: string | null;
  /** In an update's plan: what `detail` was in the installed version, when it changed. */
  previousDetail?: string | null;
}

export interface ExtensionDetail extends ExtensionSummary {
  readme: string | null;
  changelog: string | null;
  capabilities: Capability[];
  contributions: ContributionSummary;
}

/** Everything an extension contributes, for its Contributions tab. */
export interface ContributionSummary {
  skills: { name: string; description: string }[];
  instructions: { id: string; roles: InstructionRole[]; when: string | null; text: string }[];
  /** `id` is qualified: "<extensionId>/<styleId>". */
  writingStyles: { id: string; title: string; description: string }[];
  /** `models` are labels from the definition file. */
  providers: { id: string; name: string; models: string[] }[];
  /** `target`: the full command line (stdio) or the URL (http). */
  mcpServers: { name: string; transport: "stdio" | "http"; target: string; readOnlyTools: string[] }[];
  commands: CommandContribution[];
  settings: SettingSpec[];
  themes: ThemeContribution[];
  editorThemes: EditorThemeContribution[];
  previews: PreviewContribution[];
  panels: PanelContribution[];
  permissionPresets: PresetContribution[];
  composerActions: ComposerAction[];
  taskListActions: TaskListAction[];
  statusItems: StatusItem[];
  hooks: HookContribution[];
  externalAgents: ExternalAgentContribution[];
  main: MainContribution | null;
}

/** An agent outside Muon the extension lets you @-mention; `url` as written. */
export interface ExternalAgentContribution {
  /** Its own id, without the extension's. */
  id: string;
  name: string;
  description: string;
  url: string;
  /** The host shared conversations are sent to. */
  source: string;
  share: ShareMode;
}

export type InstructionRole = "thread" | "subagent";

export interface CommandContribution {
  /** Qualified: "<extensionId>.<id>". */
  id: string;
  extensionId: string;
  title: string;
  /** ⌘K shows "<category>: <title>". */
  category: string;
  /** "lucide:<name>". */
  icon: string | null;
  action: CommandAction;
}

/**
 * `shell` runs through `extensionRunCommand`; a `prompt` with `send` can go through `extensionRunPrompt`,
 * which also starts a thread when none is active. The UI handles the rest.
 */
export type CommandAction =
  /** `confirm`: show the command line and ask first. */
  | { kind: "shell"; command: string; cwd: "thread" | "project"; confirm: boolean }
  /** `send: false` puts the text in the composer instead. */
  | { kind: "prompt"; text: string; send: boolean }
  | { kind: "panel"; panel: string }
  /** Delivered to the extension's `main` page. */
  | { kind: "code"; name: string };

export interface ThemeContribution {
  /** Qualified: "<extensionId>/<themeId>", the `appearance.colorTheme` value. */
  id: string;
  extensionId: string;
  title: string;
  light: ThemeVariant | null;
  dark: ThemeVariant | null;
}

/** Validated values; missing tokens fall back to Muon's. */
export interface ThemeVariant {
  colors: Partial<Record<ColorToken, string>>;
  /** Monaco palette keys (src/features/inspector/monaco/themes.ts), hex only. */
  editor: Record<string, string>;
}

export type ThemeAppearance = "light" | "dark";

/** How an editor theme file is written, detected by the engine. */
export type EditorThemeFormat =
  /** Monaco's `IStandaloneThemeData`: base, inherit, rules, colors. */
  | "monaco"
  /** A VS Code color theme (colors, TextMate tokenColors); the UI converts it. */
  | "vscode";

export interface EditorThemeContribution {
  /** Qualified: "<extensionId>/<themeId>", an `editor.theme` value. */
  id: string;
  extensionId: string;
  title: string;
  appearance: ThemeAppearance;
  format: EditorThemeFormat;
  /**
   * The validated file without comments, reduced to the keys its format uses
   * (Monaco: base, inherit, rules, colors; VS Code: type, colors, tokenColors).
   */
  theme: JsonValue;
}

export type ColorToken =
  | "background" | "foreground" | "card" | "card-foreground" | "popover" | "popover-foreground"
  | "primary" | "primary-foreground" | "secondary" | "secondary-foreground" | "muted" | "muted-foreground"
  | "accent" | "accent-foreground" | "destructive" | "border" | "input" | "ring"
  | "status-working" | "status-waiting" | "status-done" | "status-failed" | "status-idle"
  | `agent-${0 | 1 | 2 | 3 | 4 | 5 | 6 | 7}`;

export interface ComposerAction {
  extensionId: string;
  /** A qualified command id. */
  command: string;
  icon: string | null;
}

/**
 * A button next to an agent's task list, above its composer. It runs a `panel` or `code` command
 * for that agent: the panel opens with `params: { agentId }`, the code command gets `args: { agentId }`.
 */
export interface TaskListAction {
  extensionId: string;
  /** A qualified command id. */
  command: string;
  /** Defaults to the command's title. */
  title: string;
  icon: string | null;
}

/** Title-bar text, set at runtime with `muon.ui.setStatus`. */
export interface StatusItem {
  extensionId: string;
  id: string;
  tooltip: string;
  /** A qualified command id, run on click. */
  command: string | null;
}

export type BuiltinPreview = "markdown" | "html" | "svg" | "mermaid" | "image" | "code";

export type PreviewContribution =
  /** More file types for a built-in renderer. `extensions` match the end of the file name. */
  | { form: "mapping"; extensionId: string; extensions: string[]; as: BuiltinPreview; language: string | null }
  /** A sandboxed frame; `entry` is a muon-ext: URL. */
  | {
      form: "code";
      extensionId: string;
      id: string;
      title: string;
      extensions: string[];
      entry: string;
      priority: "default" | "option";
    };

export interface PanelContribution {
  extensionId: string;
  id: string;
  title: string;
  icon: string | null;
  /** A muon-ext: URL. */
  entry: string;
  scope: "global" | "project" | "thread";
  /** "sidebar": one of the activity bar's views. */
  placement: "sidebar" | null;
}

/** An extension's hidden background page. */
export interface MainContribution {
  extensionId: string;
  /** A muon-ext: URL. */
  entry: string;
  activation: "lazy" | "startup";
}

export interface PresetContribution {
  id: string;
  title: string;
  description: string;
  /** "Always allow" command patterns. */
  commands: string[];
  allowEdits: boolean;
  /** Suggested in the project overview when this file exists. */
  detectFile: string | null;
}

/** The effective set's UI contributions for one project (or none). */
export interface UiContributions {
  generation: number;
  themes: ThemeContribution[];
  editorThemes: EditorThemeContribution[];
  commands: CommandContribution[];
  composerActions: ComposerAction[];
  taskListActions: TaskListAction[];
  statusItems: StatusItem[];
  previews: PreviewContribution[];
  panels: PanelContribution[];
  mains: MainContribution[];
  /** Presets whose `detect` file exists in the asked-about project. */
  presetSuggestions: { extensionId: string; presetId: string; title: string; description: string }[];
  /** Extension id to its granted permission ids, for the frame bridge. */
  granted: Record<string, string[]>;
}

/** What to install, for `extensionPlanInstall`. */
export type InstallRequest =
  /** `source` null: the installed copy's source, else the first enabled one. `version` null: newest compatible. */
  | { kind: "marketplace"; id: string; source: string | null; version: string | null }
  | { kind: "file"; path: string }
  /** Copies a Muon extension or Claude Code plugin folder. */
  | { kind: "folder"; path: string }
  /** Links a Muon extension folder for development, reloaded on change. Asked again when a reload adds capabilities. */
  | { kind: "dev"; path: string };

/** What an install would do, for the consent dialog. Valid for 10 minutes. */
export interface InstallPlan {
  planId: string;
  id: string;
  displayName: string;
  /** Who the dialog asks the user to trust. `id` is the part of the extension id before the dot; `verified` is false for files and folders. */
  publisher: { id: string; displayName: string; verified: boolean };
  version: string;
  /** Bytes to download or copy. */
  size: number;
  /** As it will be recorded; carries the sha256 to show. */
  source: ExtensionSource;
  /** Everything it can do, grouped by risk in the dialog. */
  capabilities: Capability[];
  /** Capability ids an installed version wasn't granted, to highlight. Empty: no dialog needed. */
  newPermissions: string[];
  /** The installed version this replaces. */
  replaces: string | null;
}

export type InstallPhase = "downloading" | "verifying" | "installing" | "done" | "failed";

/** One MCP server a project's threads get: from an active extension, or the project's own `.mcp.json`. */
export interface McpServerStatus {
  /** Tools are `mcp__<name>__<tool>`. */
  name: string;
  /** null for a server from the project's own files. */
  extensionId: string | null;
  transport: "stdio" | "http";
  /** The full command line (stdio) or URL (http), as written: what approval covers. */
  target: string;
  /** Project servers: every header and env entry, naming the variables it sends and where. */
  details: McpServerDetail[];
  state: McpServerState;
}

/** One line of what a project MCP server's approval covers. */
export interface McpServerDetail {
  text: string;
  /** It sends one of Muon's own credentials (a provider key). */
  warning: boolean;
}

/** Where an added MCP server goes: the project's `.mcp.json`, or `user.mcp`, the extension every project gets. */
export type McpScope = "project" | "allProjects";

/**
 * An MCP server to add. `server` is a Claude Code `.mcp.json` entry; its env and header values may name
 * secrets as `${secret:NAME}`, whose values are in `secrets` and are saved only in `config.json`.
 */
export interface McpServerAdd {
  name: string;
  server: JsonValue;
  scope: McpScope;
  secrets: Record<string, string>;
}

/** An agent's `add_mcp_server` call. It never carries secret values; the user types those into the card. */
export interface McpServerProposal {
  id: string;
  name: string;
  server: JsonValue;
  scope: McpScope;
  /** Why the agent wants it, in its words. */
  reason: string;
  /** Each header and env entry, naming the variables and secrets it sends and where. Missing in older threads. */
  details?: McpServerDetail[];
}

export type McpServerState =
  /** From the project's files; runs only after `api.setMcpServerApproval(…, true)`. */
  | { kind: "needsApproval" }
  | { kind: "denied" }
  /** The definition can't be used, e.g. a variable it names isn't set. */
  | { kind: "invalid"; message: string }
  /** Starts when a thread needs it. */
  | { kind: "stopped" }
  | { kind: "running"; tools: string[] }
  /** Couldn't start or crashed too often; tried again a minute later. `stderr` is the end of its output. */
  | { kind: "failed"; message: string; stderr: string };

export interface ExtensionCommandOutput {
  /** null when it was killed (timeout or signal). */
  exitCode: number | null;
  /** Stdout and stderr interleaved, truncated from the front. */
  output: string;
  timedOut: boolean;
}

/** `muon.storage`: `get` returns the value or null, `keys` a string array, the rest null. */
export type StorageOp =
  | { op: "get"; key: string }
  | { op: "set"; key: string; value: JsonValue }
  | { op: "delete"; key: string }
  | { op: "keys" };

export interface FetchRequest {
  url: string;
  method?: string;
  headers?: Record<string, string>;
  body?: string;
}

export interface FetchResponse {
  status: number;
  headers: Record<string, string>;
  text: string;
}

/**
 * A code extension's call that reads or acts on agents, for `extensionAgents`. The engine checks
 * the permission each needs: `tasks` agents:read, `send` and `startThread` agents:write, the rest
 * agents:control.
 */
export type ExtensionAgentCall =
  | { method: "send"; agentId: AgentId; text: string; mode?: MessageMode | null }
  /** Returns the new thread's id. */
  | { method: "startThread"; projectId: ProjectId; prompt: string; model?: string | null }
  | { method: "stop"; agentId: AgentId }
  /** Reopens a stopped or archived thread. */
  | { method: "resume"; agentId: AgentId }
  /** Returns the fork's id. */
  | { method: "fork"; agentId: AgentId; turn: number }
  | { method: "answerQuestion"; requestId: string; answers: QuestionAnswer[] | null }
  | { method: "resolvePermission"; requestId: string; decision: PermissionDecision }
  /** Changes only the given fields. */
  | { method: "configure"; agentId: AgentId; options: Partial<AgentOptions> }
  /** Returns the agent's task list. */
  | { method: "tasks"; agentId: AgentId }
  | { method: "editTasks"; agentId: AgentId; ops: TaskOp[] };

// ---- Marketplaces --------------------------------------------------------------
// Any number of sources speak the open `muon-marketplace/1` protocol
// (docs/schemas/marketplace-index.schema.json). The list is the `extensions.marketplaces` setting.

export interface MarketplaceSource {
  id: string;
  name: string;
  /** Base URL; `index.json` and relative paths resolve against it. */
  url: string;
  enabled: boolean;
}

export interface MarketplaceSourceSummary extends MarketplaceSource {
  /** From the last index fetched; null before the first fetch. */
  extensionCount: number | null;
  fetchedAt: number | null;
  /** Why the last fetch failed; the cached index stays in use. */
  error: string | null;
}

/** `rating`: best rated first, by a Bayesian average; unrated entries last. */
export type MarketplaceSort = "relevance" | "downloads" | "updated" | "name" | "rating";

/** A source's star rating summary for one extension. Sources differ, so each entry carries its own source's. */
export interface MarketplaceRating {
  /** 1 to 5, to one decimal. */
  average: number;
  count: number;
}

/** Every field is optional. Empty text with the default sort lists featured entries first. */
export interface MarketplaceQuery {
  text?: string;
  category?: string | null;
  /** Only entries contributing at least one of these kinds, by manifest `contributes` key. Empty: no filter. */
  contributes?: string[];
  /** Only this MarketplaceSource id. */
  source?: string | null;
  installedOnly?: boolean;
  /** Default true. */
  compatibleOnly?: boolean;
  sort?: MarketplaceSort;
  /** The previous page's `nextCursor`; null or absent for the first page. */
  cursor?: string | null;
  /** Entries per page: 50 by default, at most 200. A refresh can ask for everything shown so far. */
  pageSize?: number | null;
}

export interface MarketplaceResults {
  entries: MarketplaceEntry[];
  /** Matches across all pages and sources. */
  total: number;
  /** Pass as `cursor` for the next page; null on the last page. Opaque. */
  nextCursor: string | null;
}

/** One extension in one source. The same id in two sources is two entries. */
export interface MarketplaceEntry {
  id: string;
  /** The MarketplaceSource id it's listed in. */
  source: string;
  displayName: string;
  description: string;
  publisher: { id: string; displayName: string; verified: boolean };
  categories: string[];
  keywords: string[];
  /** "lucide:<name>", or the cached icon as a data: URL. */
  icon: string | null;
  downloads: number;
  /** RFC 3339. */
  updatedAt: string;
  /** The newest version this Muon can run, else the newest. */
  latest: string;
  /** Some version can run on this Muon. */
  compatible: boolean;
  /** The installed version, if any. */
  installed: string | null;
  featured: boolean;
  /** `latest`'s permission ids. */
  permissions: string[];
  /** `latest`'s contribution counts, e.g. { themes: 1 }. */
  contributes: Record<string, number>;
  /** The source's star rating; null when it has none or doesn't rate. */
  rating: MarketplaceRating | null;
}

export interface MarketplaceDetail extends MarketplaceEntry {
  /** Newest first. `engines` is the `engines.muon` range. A yanked version was withdrawn: listed, never installed. */
  versions: { version: string; engines: string; compatible: boolean; publishedAt: string; size: number; yanked: boolean }[];
  readme: string | null;
  changelog: string | null;
  /** What `latest` can do, from its published manifest. */
  capabilities: Capability[];
  /** Other enabled sources listing the same id, to install from instead. */
  alsoIn: string[];
  /** The ratings those other sources give it, where they have one. */
  alsoRated: { source: string; rating: MarketplaceRating }[];
  /** The source takes ratings. Muon sends one only for an extension installed from it, or rated before. */
  acceptsRatings: boolean;
}

// ---- Hooks ---------------------------------------------------------------------
// Compatible with Claude Code's: inputs use its snake_case field names so its hook
// scripts work unchanged; outputs are Muon's flat shape.

export type HookEvent =
  | "SessionStart"
  | "UserPromptSubmit"
  | "PreToolUse"
  | "PermissionRequest"
  | "PostToolUse"
  | "Stop"
  | "SubagentStop"
  | "Notification";

/**
 * PreToolUse: allow (skips the permission check), deny, ask. PermissionRequest: allow, deny.
 * UserPromptSubmit, PostToolUse, Stop, SubagentStop: block. The first deny or block wins.
 */
export type HookDecision = "allow" | "deny" | "ask" | "block";

/** What a hook receives: JSON on stdin (command hooks) or the handler's argument (code hooks). */
export type HookInput = {
  /** The thread. */
  session_id: AgentId;
  /** The thread or one of its subagents. */
  agent_id: AgentId;
  project_id: ProjectId;
  /** The agent's worktree. */
  cwd: string;
} & HookEventInput;

export type HookEventInput =
  | { hook_event_name: "SessionStart"; source: "startup" | "resume" }
  | { hook_event_name: "UserPromptSubmit"; prompt: string; attachments: Attachment[] }
  | { hook_event_name: "PreToolUse"; tool_name: string; tool_input: JsonValue }
  | { hook_event_name: "PermissionRequest"; tool_name: string; tool_input: JsonValue; title: string; detail: string | null }
  | { hook_event_name: "PostToolUse"; tool_name: string; tool_input: JsonValue; tool_response: HookToolResponse }
  /** `stop_hook_active`: a stop hook already kept this turn going. */
  | { hook_event_name: "Stop" | "SubagentStop"; stop_hook_active: boolean; last_reply: string }
  | { hook_event_name: "Notification"; kind: "waiting" | "finished"; message: string };

export interface HookToolResponse {
  is_error: boolean;
  /** The transcript's one-line summary. */
  summary: string;
  /** What the model sees. */
  output: string;
}

/** What a hook returns; every field is optional and `{}` means proceed. */
export interface HookOutput {
  decision?: HookDecision | null;
  reason?: string | null;
  additionalContext?: string | null;
  /** PreToolUse: the input to use instead. Rewrites chain. */
  updatedInput?: JsonValue;
  /** UserPromptSubmit: the message to send instead. */
  updatedPrompt?: string | null;
}

/** A command hook from a manifest's `contributes.hooks`. `matcher` is a regex over tool names; null matches all. */
export interface HookContribution {
  event: HookEvent;
  matcher: string | null;
  command: string;
  timeoutSeconds: number;
}

/** A code hook a `main` page registered with `muon.hooks.on`. */
export interface CodeHookRegistration {
  /** Assigned by the frame bridge; comes back in `extensionHookCall`. */
  id: string;
  event: HookEvent;
  matcher: string | null;
}

/**
 * A project file that defines hooks (`.muon/hooks.json`, `.claude/settings.json`, `.claude/settings.local.json`).
 * Its hooks run only once the user approves them as written.
 */
export interface ProjectHookFileStatus {
  /** Relative to the project. */
  file: string;
  /** With matchers mapped to Muon's tool names. */
  hooks: HookContribution[];
  /** `needsApproval` when new or changed since the user decided. */
  state: "needsApproval" | "approved" | "denied";
}

// ---- Processes: shell commands agents ran ------------------------------------

export type ProcessId = string;

export interface ProcessInfo {
  id: ProcessId;
  /** The agent that ran it, and its thread. */
  agentId: AgentId;
  threadId: AgentId;
  /** The `bash` call that started it; null for a widget's run button. */
  callId: string | null;
  command: string;
  cwd: string;
  /** Started in the background: it outlives the call that started it. */
  background: boolean;
  pid: number | null;
  startedAt: number;
  endedAt: number | null;
  status: ProcessStatus;
  /** Local ports it announced, e.g. 5173 from `http://localhost:5173/`. */
  ports: number[];
}

/** `killed`: stopped by the user, an agent or Muon, or ended by a signal. */
export type ProcessStatus =
  | { state: "running" }
  | { state: "exited"; code: number }
  | { state: "killed" }
  | { state: "timedOut" };

/** What a process printed (stdout and stderr together). Long output keeps its start (`head`) and latest part (`tail`). */
export interface ProcessLog {
  head: string;
  /** Empty unless `omitted` bytes were dropped between `head` and `tail`. */
  tail: string;
  omitted: number;
  /** Byte offset just past the last byte included; live `processOutput` continues from here. */
  end: number;
}

// ---- Participants and external agents (docs/external-agents.md) ------------

/** Someone in a thread besides the user: the thread's agent (implicit), an external agent, or later another user. */
export interface Participant {
  id: string;
  kind: ParticipantKind;
  name: string;
  /** `lucide:<name>` or a small `data:` URL. */
  icon: string | null;
  /** `#rgb` or `#rrggbb`, as the agent declares; the UI picks one when absent. */
  color?: string;
  /** Where its messages come from, e.g. the agent's host. */
  source: string;
  extensionId: string | null;
}

export type ParticipantKind = "agent" | "external" | "user";

/** What an external agent is sent: the whole conversation, or what happened since its last reply. */
export type ShareMode = "full" | "sinceLastMention";

/** `inputRequired`: it answered with a question; mentioning it again continues. */
export type ExternalReplyStatus = "done" | "inputRequired" | "failed" | "cancelled" | "interrupted";

/** `missing`: a token or environment variable it needs isn't set. */
export type ExternalAuthStatus = "none" | "ready" | "missing";

/** An external agent the user can mention. */
export interface ExternalAgentSummary {
  id: string;
  name: string;
  icon: string | null;
  /** `#rgb` or `#rrggbb`, as declared. */
  color: string | null;
  description: string;
  /** The host conversations are sent to. */
  source: string;
  url: string;
  share: ShareMode;
  extensionId: string | null;
  auth: ExternalAuthStatus;
  /** Its token is saved in Settings (`setExternalAgentToken`). */
  takesToken: boolean;
  /** May it be sent files, in the project asked about. */
  files: ExternalFilePolicy;
  /** May the thread's agent ask it on its own, in the project asked about. */
  agentInitiated: AgentContactPolicy;
  /** Off when listed in `externalAgents.disabled`: it can't be mentioned. */
  enabled: boolean;
  /** The `~/.muon/agents` file that declares it; null for an extension's. */
  file: string | null;
  /** What its saved secret is, e.g. "API key (X-Api-Key header)"; null when it takes none. */
  credential: string | null;
  /** Its Agent Card as last read; null until Muon has read it. */
  card: AgentCardInfo | null;
}

// ---- Agent cards (docs/external-agents.md §10) ----

/** What an agent's card says, as Muon read it and what it makes of it. */
export interface AgentCardInfo {
  cardUrl: string;
  name: string;
  description: string;
  version: string;
  provider: AgentProviderInfo | null;
  documentationUrl: string | null;
  iconUrl: string | null;
  /** The interface Muon talks to; null when it offers none Muon speaks. */
  endpoint: AgentInterfaceInfo | null;
  /** Every interface it declares, preferred first. */
  interfaces: AgentInterfaceInfo[];
  streaming: boolean;
  pushNotifications: boolean;
  extendedCard: ExtendedCardState;
  extensions: AgentExtensionInfo[];
  /** Media types it takes and returns, its skills' own included. */
  inputModes: string[];
  outputModes: string[];
  skills: AgentSkillInfo[];
  auth: CardAuth;
  signature: CardSignature;
  /** Where it falls short of the spec, by field. */
  problems: CardProblem[];
  /** What Muon makes of it: unsupported transports, auth it can't do, … */
  notes: string[];
  /** When it was read (ms since the epoch). */
  fetchedAt: number;
  /** Why this is an older copy: the last read failed (e.g. offline). */
  stale: string | null;
  /** The endpoint the card now names, when it moved off the origin the user agreed to; Muon sends nothing there until the user accepts it. */
  movedEndpoint: string | null;
}

export interface AgentProviderInfo {
  organization: string;
  url: string | null;
}

export interface AgentInterfaceInfo {
  url: string;
  binding: string;
  protocolVersion: string;
  tenant: string | null;
}

export interface AgentExtensionInfo {
  uri: string;
  required: boolean;
}

export interface AgentSkillInfo {
  id: string;
  name: string;
  description: string;
  tags: string[];
  examples: string[];
  inputModes: string[];
  outputModes: string[];
}

/** The credential a card asks for: `needs` is e.g. "an API key in the X-Api-Key header". */
export interface CardAuth {
  needs: string | null;
  supported: boolean;
}

export type ExtendedCardState = "none" | "needsCredentials" | "fetched" | "failed";

export type SignatureState = "unsigned" | "verified" | "unverified" | "invalid";

export interface CardSignature {
  state: SignatureState;
  /** Which key, or what's missing. */
  detail: string | null;
}

/** A card field that breaks the spec; fatal ones keep Muon from using it. */
export interface CardProblem {
  /** e.g. `skills[2].tags`; empty for the card as a whole. */
  path: string;
  message: string;
  fatal: boolean;
}

/** An agent found from a URL, before it's added (`discoverExternalAgent`). */
export interface DiscoveredAgent {
  /** An id for `~/.muon/agents/<id>.json`, free to use. */
  suggestedId: string;
  card: AgentCardInfo;
  /** The agent already added with this card, if any. */
  existing: string | null;
}

/** Whether the thread's agent may ask an external agent on its own (docs/external-agents.md §9). */
export type AgentContact = "ask" | "allow" | "never";

/** An agent's `agentInitiated` in a project: its declaration, the user's choice (which wins), and the result. */
export interface AgentContactPolicy {
  contact: AgentContact;
  declared: AgentContact;
  user: AgentContact | null;
}

export type Initiator = "agent";

/** What an agent asked an external agent. */
export interface AgentQuestion {
  /** The thread, or the subagent that asked. */
  agentId: AgentId;
  text: string;
  /** False when only the message was sent, without the conversation. */
  sharesThread: boolean;
}

/** The card shown before an agent asks an external agent. */
export interface ExternalAskRequest {
  participantId: string;
  name: string;
  icon: string | null;
  source: string;
  askedBy: AgentId;
  /** A subagent's title; null for the thread's agent. */
  askedByName: string | null;
  message: string;
  sharesThread: boolean;
  files: string[];
  /** Not in the thread yet: allowing also shares the thread with it. */
  joins: boolean;
}

/** Whether an external agent may be sent files. `allowReads`: files matching its globs go without asking. */
export type FileAccess = "ask" | "allowReads" | "never";

/** An agent's file access in a project: its declaration, the user's rule (which wins), and the result. */
export interface ExternalFilePolicy {
  access: FileAccess;
  /** Sent without asking. */
  globs: string[];
  declaredAccess: FileAccess;
  declaredGlobs: string[];
  /** null follows the declaration. */
  userAccess: FileAccess | null;
  /** "Always allow" globs saved for this project. */
  userGlobs: string[];
}

export interface FileShareRequest {
  id: string;
  participantId: string;
  files: FileShareEntry[];
  /** Requested paths that won't be sent whatever the answer, and why. */
  skipped: SkippedFile[];
  /** `user`: paths the user wrote or attached; `agent`: the agent asked. */
  /** `threadAgent`: the thread's agent named them in `ask_external_agent`. */
  by: "user" | "agent" | "threadAgent";
  reason: string | null;
  /** What "Always allow" saves; null when only secrets are asked about. */
  suggestedGlob: string | null;
}

export interface FileShareEntry {
  path: string;
  bytes: number;
  /** Looks like a secret or key file: sent only with `allowWithSecrets`. */
  secret: boolean;
}

/** `allowWithSecrets`: every listed file, secrets included, this time only. */
export type FileShareDecision = "allowOnce" | "allowAlways" | "allowWithSecrets" | "deny";

export interface SharedFile {
  path: string;
  bytes: number;
}

export interface SkippedFile {
  path: string;
  reason: string;
}

/** A file an external agent sent, saved as `artifact:external/<agent>/<name>`. */
export interface ReceivedFile {
  path: string;
  bytes: number;
}

// ---- Scheduled threads (docs/scheduled-threads.md) ------------------------

/** A thread that waits for its trigger before it runs its prompt. */
export interface Schedule {
  /** What the thread is asked to do once it starts. */
  prompt: string;
  /** It starts once every condition holds. */
  trigger: ScheduleCondition[];
  state: ScheduleState;
  /** Why it waits for the user, while `state` is "blocked". */
  blockedReason?: string;
  /** What its worktree is planned to start from; decided again when it fires. */
  base: ScheduleBase;
  /** The thread whose agent scheduled it; absent when the user did. */
  scheduledBy?: AgentId;
}

export type ScheduleCondition =
  /** Other threads, with their subagents, are done: idle after a turn, or moved to Done. */
  | { type: "afterThreads"; threadIds: AgentId[]; when: WaitFor }
  /** A moment (ms since the epoch), picked in the user's local time. */
  | { type: "at"; time: number };

export type WaitFor = "allDone" | "anyDone";

export type ScheduleState = "waiting" | "blocked" | "fired";

/** What a scheduled thread's worktree starts from. */
export interface ScheduleBase {
  /** The one dependency whose unmerged branch it builds on; null: the project's checkout when it fires. */
  threadId: AgentId | null;
  /** That branch, or the project's current branch; null outside git. */
  branch: string | null;
}

/** An agent's `schedule_thread` call, waiting for the user to confirm. */
export interface ScheduleProposal {
  id: string;
  title: string;
  prompt: string;
  trigger: ScheduleCondition[];
  base: ScheduleBase;
}

/** A new scheduled thread, from the composer. */
export interface ScheduleRequest {
  prompt: string;
  trigger: ScheduleCondition[];
  title?: string | null;
  options: AgentOptions;
}

/** Changes to a schedule or a proposal; absent fields stay as they are. */
export interface ScheduleEdit {
  title?: string | null;
  prompt?: string | null;
  trigger?: ScheduleCondition[] | null;
}

/** A message for the user once its trigger is met, set by a thread's agent; nothing runs (docs/scheduled-threads.md §8). */
export interface Reminder {
  id: string;
  message: string;
  /** It fires once every condition holds, by the same rules as a scheduled thread. */
  trigger: ScheduleCondition[];
  /** "waiting" or "blocked"; one that fired is gone. */
  state: ScheduleState;
  /** Why it waits for the user, while `state` is "blocked". */
  blockedReason?: string;
}

/** What the running engine was built from (`api.engineInfo`), for the protocol handshake. */
export interface EngineInfo {
  /** The protocol fingerprint; compare with `PROTOCOL` from "virtual:muon-protocol". */
  protocol: string;
  /** The package version, plus `+<short commit>` from a git checkout. */
  version: string;
  /** `api.restartApp` can bring up a rebuilt engine: only under `pnpm dev:steady`'s launcher. */
  canRestart: boolean;
}
