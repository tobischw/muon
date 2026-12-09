// Generated from crates/muon-protocol/src/protocol.rs by crates/muon-protocol/tests/protocol_ts.rs.
// Don't edit. Change the Rust types, then run `pnpm gen:protocol`.
// Source hash: edb2c4b5d39e

export type JsonValue =
  number | string | boolean | Array<JsonValue> | { [key in string]: JsonValue } | null;

export type Envelope = {
  /**
   * Monotonic across the whole engine; lets the UI order and de-duplicate.
   */
  seq: number;
  agentId: string;
  at: number;
  /**
   * Who caused it, when that was a person on a runner rather than the
   * local user (docs/remote-runners.md §12): their client id. Absent for
   * the local user and for what agents do on their own.
   */
  by?: string;
  /**
   * Whose Muon called the model for this event, in a shared project's
   * `members` mode (docs/multiplayer/protocol.md §9.6). Absent for steps
   * the host's own loop ran.
   */
  loop?: string;
  event: AgentEvent;
};

/**
 * The history the UI starts from, and the last `seq` the engine handed out when it was taken.
 * `last_seq` can exceed every event's own `seq`: merged streaming deltas keep their first `seq`.
 * Live events at or below it are already in `events`, so the UI drops them.
 */
export type Snapshot = {
  events: Array<Envelope>;
  lastSeq: number;
  /**
   * Shared hosts' project items (membership, roles, policy), oldest first.
   */
  projectEvents?: Array<ProjectEnvelope>;
};

export type AgentEvent =
  | { type: "spawned"; agent: AgentInfo }
  | { type: "status"; status: AgentStatus; activity: string | null }
  | { type: "configured"; options: AgentOptions }
  | {
      type: "userMessage";
      turn: number;
      text: string;
      /**
       * Files sent with the message. Absent from older logs.
       */
      attachments?: Array<Attachment>;
      /**
       * Members the message mentions, in a shared project.
       */
      mentions?: Array<string>;
      /**
       * Skills the message starts with `/name`, whose instructions the
       * agent got with it (docs/skills.md).
       */
      skills?: Array<string>;
    }
  | { type: "thinkingDelta"; text: string }
  | { type: "textDelta"; text: string }
  | { type: "toolStarted"; call: ToolCall }
  | { type: "toolFinished"; result: ToolResult }
  | { type: "cited"; sources: Array<WebSource> }
  | { type: "permissionRequested"; request: PermissionRequest }
  | { type: "permissionResolved"; requestId: string; decision: PermissionDecision }
  | { type: "usage"; usage: Usage }
  | { type: "checkpoint"; turn: number; sha: string }
  | { type: "notice"; message: string }
  | { type: "turnInterrupted"; message: string }
  | { type: "retrying"; message: string; retryAt: number; offline: boolean }
  | { type: "stepRestarted"; reason: string; discarded: Array<StreamedPart> }
  | { type: "approvalsPending"; message: string }
  | { type: "deleted" }
  | { type: "noteLeft"; note: string }
  | { type: "notesRead" }
  | { type: "widgetShown"; widget: Widget }
  | { type: "widgetSubmitted"; widgetId: string; values: { [key in string]: JsonValue } }
  | { type: "widgetCommandRan"; widgetId: string; command: string; ok: boolean; summary: string }
  | { type: "widgetDismissed"; widgetId: string }
  | {
      type: "messageQueued";
      messageId: string;
      text: string;
      mode: MessageMode;
      attachments?: Array<Attachment>;
      /**
       * Members the message mentions, in a shared project.
       */
      mentions?: Array<string>;
    }
  | { type: "messageDelivered"; messageId: string }
  | { type: "messageCancelled"; messageId: string }
  | { type: "questionAsked"; request: QuestionRequest }
  | { type: "questionAnswered"; requestId: string; answers: Array<QuestionAnswer> | null }
  | { type: "artifactDeleted"; path: string }
  | { type: "fileFocused"; path: string }
  | { type: "fileDiscarded"; path: string }
  | { type: "pinned"; pinned: boolean }
  | { type: "retitled"; title: string; automatic: boolean }
  | { type: "archived"; archived: boolean; automatic: boolean }
  | { type: "movedToFolder"; folderId: string | null }
  | {
      type: "compacted";
      summary: string | null;
      /**
       * Why now. Absent from older events.
       */
      reason?: CompactionReason;
      /**
       * Old tool outputs cleared from what the model sees (Muon's own
       * clearing, for models without server-side context editing).
       */
      clearedOutputs?: number;
      /**
       * About how many prompt tokens it saved, when known.
       */
      savedTokens?: number;
    }
  | { type: "contextUsed"; context: ContextUsage }
  | {
      type: "modelCall";
      /**
       * `provider:model`, the request's.
       */
      model: string;
      /**
       * What one call of it took, in milliseconds.
       */
      durationMs: number;
      /**
       * This call's tokens. Empty when the call failed.
       */
      usage: Usage;
      /**
       * Why the call failed, when it did. Retries are not included here;
       * the engine counts those separately.
       */
      error?: string;
    }
  | { type: "tasksChanged"; tasks: Array<Task>; by: TaskEditor }
  | { type: "stepsCollapsed"; fromCallId: string; toCallId: string; summary: string }
  | { type: "nextStepsSuggested"; turn: number; prompts?: Array<string>; testCommand?: string }
  | {
      type: "hookRan";
      /**
       * `None` for a project hook (`.muon/hooks.json`, `.claude/settings.json`).
       */
      extensionId: string | null;
      event: HookEvent;
      /**
       * It ran and its output parsed. A failed hook never blocks.
       */
      ok: boolean;
      decision: HookDecision | null;
      reason: string | null;
      /**
       * It changed the tool input or the prompt.
       */
      rewrote: boolean;
      addedContext: boolean;
      ms: number;
    }
  | { type: "processUpdated"; process: ProcessInfo }
  | { type: "terminalShared"; processId: string; shared: boolean }
  | { type: "participantJoined"; participant: Participant }
  | { type: "participantLeft"; participantId: string }
  | {
      type: "mentionSent";
      messageId: string;
      text: string;
      to: Array<string>;
      /**
       * Files the user attached; each agent gets them per its file access.
       */
      attachments?: Array<Attachment>;
    }
  | {
      type: "externalReplyStarted";
      messageId: string;
      participantId: string;
      /**
       * `agent` when the thread's agent (or a subagent) asked with
       * `ask_external_agent`, not the user (docs/external-agents.md §9).
       */
      initiatedBy?: Initiator;
      /**
       * With `initiated_by`: who asked, and what.
       */
      question?: AgentQuestion;
    }
  | {
      type: "externalMessage";
      messageId: string;
      participantId: string;
      text: string;
      status: ExternalReplyStatus;
      error: string | null;
      contextId?: string;
      taskId?: string;
      /**
       * Files it sent, saved as thread artifacts.
       */
      files?: Array<ReceivedFile>;
      initiatedBy?: Initiator;
    }
  | { type: "externalFilesRequested"; messageId: string; request: FileShareRequest }
  | {
      type: "externalFilesResolved";
      messageId: string;
      requestId: string;
      decision: FileShareDecision;
      /**
       * The glob "Always allow" saved for the agent.
       */
      rule?: string;
    }
  | {
      type: "externalFilesSent";
      messageId: string;
      participantId: string;
      files: Array<SharedFile>;
      skipped?: Array<SkippedFile>;
    }
  | { type: "scheduled"; schedule: Schedule }
  | { type: "scheduleChanged"; schedule: Schedule }
  | { type: "scheduleBlocked"; reason: string }
  | { type: "scheduleFired"; reason: string }
  | { type: "scheduleProposed"; proposal: ScheduleProposal }
  | {
      type: "scheduleProposalResolved";
      proposalId: string;
      threadId: string | null;
      recurringId?: string;
    }
  | { type: "reminderSet"; reminder: Reminder }
  | { type: "reminderFired"; reminderId: string; message: string; reason: string }
  | { type: "reminderCancelled"; reminderId: string }
  | { type: "problemReported"; report: ProblemReport }
  | { type: "mcpServerProposed"; proposal: McpServerProposal }
  | { type: "mcpServerProposalResolved"; proposalId: string; addedAs: string | null }
  | { type: "layoutSuggested"; suggestion: LayoutSuggestion }
  | { type: "layoutShared"; suggestion: LayoutSuggestion }
  | { type: "memoryChanged"; scope: MemoryScope; text?: string; previous?: string }
  | { type: "commented"; comment: Comment }
  | { type: "commentRemoved"; commentId: string }
  | { type: "fileEdited"; path: string; sha: string }
  | { type: "waitingForBudget"; member: string }
  | { type: "turnPaused"; turn: number; reason: PauseReason; loop: string }
  | { type: "turnResumed"; turn: number; loop: string }
  | { type: "turnTakenOver"; turn: number; from: string; to: string }
  | { type: "turnWaiting"; turn: number; for: string }
  | { type: "scheduleRunMissed"; due: number }
  | { type: "finished"; outcome: Outcome }
  | { type: "mergeChecked"; state: MergeState | null }
  | { type: "conflictsSentToAgent"; targetHead: string; message: string }
  | { type: "mergeRequested"; target: string; by?: string }
  | { type: "mergeRequestEnded"; end: MergeRequestEnd };

export type AgentInfo = {
  id: string;
  parentId: string | null;
  /**
   * The thread this agent belongs to (its own id for threads).
   */
  rootId: string;
  projectId: string;
  kind: AgentKind;
  title: string;
  /**
   * Index into the UI's agent palette, so an agent keeps its color everywhere.
   */
  color: number;
  options: AgentOptions;
  /**
   * Directory the agent works in (a git worktree for threads in a repo).
   */
  cwd: string;
  branch: string | null;
  forkedFrom: ForkOrigin | null;
  createdAt: number;
  /**
   * A context agent updating the document from recent changes, rather than building it.
   */
  updatesContext?: boolean;
  /**
   * The runner the thread runs on (docs/remote-runners.md); `None` for
   * this machine. Set by the desktop's hub, never by an engine.
   */
  runner?: string;
  /**
   * Who started the thread, in a shared project. Absent in older logs,
   * and for threads that aren't shared.
   */
  startedBy?: string;
};

export type AgentKind = "thread" | "subagent" | "fork" | "context";

export type ForkOrigin = { agentId: string; turn: number };

export type AgentStatus =
  "thinking" | "working" | "waiting" | "idle" | "done" | "failed" | "cancelled" | "interrupted";

export type AgentOptions = { model: string; effort: Effort; mode: PermissionMode };

export type Effort = "low" | "medium" | "high" | "xhigh" | "max";

export type PermissionMode = "ask" | "autoEdit" | "fullAuto";

/**
 * A run of streamed text or thinking, by its length in UTF-16 code units
 * (how the UI counts string length).
 */
export type StreamedPart = { kind: StreamedKind; length: number };

export type StreamedKind = "text" | "thinking";

export type ToolCall = {
  id: string;
  name: string;
  /**
   * Human summary of the call, e.g. "Read src/main.rs".
   */
  title: string;
  /**
   * Optional longer detail (a command line, a search pattern).
   */
  detail: string | null;
  /**
   * Set when this call spawned a subagent.
   */
  childAgentId: string | null;
  /**
   * What the call is for, in the agent's own few words ("Check repo
   * status"), from tools that ask for it (`bash`). Shown in place of
   * `title`, which stays what the call literally does.
   */
  description?: string;
};

export type ToolResult = {
  callId: string;
  ok: boolean;
  /**
   * Very short result, e.g. "+12 −3", "42 lines", "exit 1".
   */
  summary: string;
  /**
   * Output shown when the row is expanded. Truncated.
   */
  output: string;
  /**
   * Set for file edits, so the transcript can show the change inline.
   */
  patch: Patch | null;
  /**
   * Image files (worktree-relative) the call produced or read.
   */
  images: Array<string>;
  /**
   * Pages the call found or read, e.g. a web search's results.
   */
  links?: Array<WebSource>;
};

/**
 * A web page an agent drew on: a search result, a page it read, a citation.
 */
export type WebSource = { url: string; title?: string };

export type Patch = {
  path: string;
  /**
   * Text before the edit (the replaced snippet, or the old file). Empty for new files.
   */
  before: string;
  after: string;
};

export type PermissionRequest = {
  id: string;
  tool: string;
  title: string;
  detail: string | null;
  /**
   * The rule "Always allow" would save, e.g. `pnpm test *`.
   */
  suggestedRule: string | null;
  /**
   * The rule allows a build or test, which runs code from the project
   * that the agent can change; the prompt says so.
   */
  ruleRunsProjectCode?: boolean;
  /**
   * Set when an agent wants to ask an external agent (docs/external-agents.md §9).
   */
  externalAsk?: ExternalAskRequest;
};

export type QuestionRequest = {
  id: string;
  questions: Array<Question>;
  /**
   * The members the agent addressed (`ask_user` with `to`); empty: anyone who may answer.
   */
  to?: Array<string>;
};

export type Question = {
  question: string;
  /**
   * A very short label for the question, e.g. "Database".
   */
  header: string | null;
  options: Array<QuestionOption>;
  multiSelect: boolean;
};

export type QuestionOption = { label: string; description: string | null };

export type QuestionAnswer = {
  question: string;
  /**
   * Labels of the chosen options.
   */
  selected: Array<string>;
  /**
   * The user's own answer instead of, or in addition to, the options.
   */
  other: string | null;
};

export type PermissionDecision = "allowOnce" | "allowAlways" | "deny";

/**
 * A problem an agent reported with its task or its environment.
 */
export type ProblemReport = {
  /**
   * One line: what's wrong.
   */
  summary: string;
  /**
   * What it tried and what it saw.
   */
  details?: string;
  kind?: ProblemKind;
};

/**
 * What a reported problem is with.
 */
export type ProblemKind = "task" | "environment" | "tool";

/**
 * Why earlier context was compacted.
 */
export type CompactionReason = "threshold" | "turnStart" | "idle" | "phaseDone";

/**
 * How full an agent's context is, for the model it runs on.
 */
export type ContextUsage = {
  /**
   * The model it was measured for.
   */
  model: string;
  /**
   * The prompt's size now: what the last reply reported (input, cache
   * reads and writes), plus an estimate of what was added since.
   */
  promptTokens: number;
  /**
   * The part of the last request's prompt that was read from the cache.
   */
  cachedTokens: number;
  /**
   * Output tokens of the current turn so far.
   */
  turnOutputTokens: number;
  /**
   * The model's context window and output limit; `None` when unknown.
   */
  contextWindow: number | null;
  maxOutputTokens: number | null;
  /**
   * The prompt size compaction happens at: `context.compactAtTokens`,
   * lowered to 80% of the window when that's smaller.
   */
  compactAt: number;
};

export type Usage = {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
};

export type Outcome =
  { kind: "done"; summary: string } | { kind: "failed"; error: string } | { kind: "cancelled" };

export type Project = {
  id: string;
  name: string;
  path: string;
  isGit: boolean;
  /**
   * The model for new threads in this project, as `provider:model`.
   * Their subagents take it from the thread. `None` uses the global default.
   */
  defaultModel?: string;
};

/**
 * A project Muon created from a prompt, and the thread it started on it.
 */
export type NewProject = { project: Project; threadId: string };

export type ModelInfo = {
  /**
   * Qualified as `<providerId>:<modelId>`.
   */
  id: string;
  label: string;
  /**
   * The provider's display name.
   */
  provider: string;
  providerId: string;
  note: string;
  /**
   * Its provider has a usable key, or needs none.
   */
  available: boolean;
  contextWindow: number | null;
  pricing: ModelPricing | null;
};

/**
 * USD per million tokens. Cost of a turn: each `Usage` count times its price.
 */
export type ModelPricing = {
  input: number | null;
  output: number | null;
  cacheRead: number | null;
  cacheWrite: number | null;
};

/**
 * The wire protocol a provider speaks.
 */
export type ProviderApi =
  "anthropic-messages" | "openai-responses" | "openai-chat" | "gemini" | "bedrock";

/**
 * Where a provider's key comes from: the keychain, an environment variable,
 * a command, nowhere, or not needed (local models).
 */
export type KeyStatus = "saved" | "env" | "command" | "missing" | "notNeeded";

/**
 * A command that prints a provider's key, as Settings shows it.
 */
export type KeyCommandInfo = {
  command: string;
  /**
   * The setting that holds it: `auth.command` (Anthropic's, like Claude
   * Code's `apiKeyHelper`) or `auth.commands` (every other provider's).
   */
  setting: string;
  /**
   * The organization's managed.json sets it.
   */
  byOrganization: boolean;
  /**
   * The organization locked it, so it can't be changed here.
   */
  locked: boolean;
};

export type ProviderSummary = {
  id: string;
  name: string;
  api: ProviderApi;
  builtIn: boolean;
  /**
   * The user's file, for user providers and overrides of built-in ones.
   */
  path: string | null;
  keyStatus: KeyStatus;
  keyEnv: string | null;
  /**
   * The command its key comes from, when `key_status` is `command`.
   */
  keyCommand?: KeyCommandInfo;
  /**
   * Why the file couldn't be used. A broken override of a built-in
   * provider is reported here while the built-in definition stays in use.
   */
  error: string | null;
  models: Array<ModelInfo>;
  /**
   * The extension that contributes this provider; `None` for core and
   * user providers.
   */
  extensionId: string | null;
  /**
   * Its server runs on this machine (a loopback base URL), so its models
   * are local.
   */
  local: boolean;
  /**
   * The model families of each tier it lists now, for building model
   * profiles.
   */
  tiers: ProviderTierModels;
};

/**
 * A provider's model families per tier, best first, as its `tiers` order
 * them. A family with no listed model is left out.
 */
export type ProviderTierModels = {
  frontier: Array<TierModel>;
  standard: Array<TierModel>;
  fast: Array<TierModel>;
};

/**
 * One model family of a provider's tier.
 */
export type TierModel = {
  /**
   * The model profile entry that names the family, `<providerId>:<glob>`,
   * so a profile follows its new releases.
   */
  entry: string;
  /**
   * Qualified: the newest model of the family the provider lists now.
   */
  model: string;
};

/**
 * A model profile for the picker, with the model each tier resolves to now
 * (docs/model-routing.md).
 */
export type ModelProfileSummary = {
  /**
   * `<extensionId>/<profileId>`, or `user/<id>` for the user's own: the
   * value `agent.modelProfile` takes.
   */
  id: string;
  title: string;
  description: string;
  frontier: ProfileTierChoice;
  standard: ProfileTierChoice;
  fast: ProfileTierChoice;
};

export type ProfileTierChoice = {
  /**
   * Qualified. `None` when none of the tier's entries resolves now, so
   * the thread's own provider serves it.
   */
  model: string | null;
  /**
   * Providers the tier names that have no key, when none resolves.
   */
  needsKeys: Array<string>;
};

/**
 * One rate limit, as the provider's last reply reported it.
 */
export type RateLimit = {
  /**
   * From the provider file, e.g. "Tokens".
   */
  name: string;
  limit: number | null;
  remaining: number | null;
  resetsAt: number | null;
};

/**
 * The credit a provider's key has, in USD. `None` means the provider
 * doesn't say.
 */
export type Balance = { remaining: number | null; limit: number | null; used: number | null };

/**
 * What a provider last said about the room that is left.
 */
export type ProviderLimits = {
  providerId: string;
  /**
   * From the headers of the latest reply; empty until one arrives.
   */
  rateLimits: Array<RateLimit>;
  /**
   * When that reply arrived.
   */
  rateLimitsAt: number | null;
  balance: Balance | null;
  balanceAt: number | null;
  /**
   * Why the latest balance request failed.
   */
  balanceError: string | null;
};

/**
 * Engine-wide news that isn't about any agent. Never persisted.
 */
export type EngineEvent =
  | {
      type: "modelsChanged";
      providers: Array<ProviderSummary>;
      /**
       * Every provider's models, as `models()` returns them.
       */
      models: Array<ModelInfo>;
    }
  | { type: "extensionsChanged"; generation: number }
  | { type: "providerLimitsChanged"; limits: ProviderLimits }
  | {
      type: "extensionInstallProgress";
      planId: string;
      phase: InstallPhase;
      received: number;
      total: number;
      /**
       * Set when `phase` is `failed`.
       */
      error: string | null;
    }
  | { type: "extensionProblem"; id: string; message: string }
  | { type: "mcpServersChanged"; projectId: string }
  | { type: "memoryChanged"; projectId: string }
  | { type: "skillsChanged"; projectId?: string }
  | { type: "contextChanged"; projectId: string }
  | { type: "marketplacesChanged"; sources: Array<MarketplaceSourceSummary> }
  | {
      type: "processOutput";
      processId: string;
      threadId: string;
      offset: number;
      end: number;
      text: string;
    }
  | { type: "foldersChanged"; projectId: string; folders: Array<ThreadFolder> }
  | { type: "recurringSchedulesChanged"; projectId: string; schedules: Array<RecurringSchedule> }
  | {
      type: "filesChanged";
      threadId?: string;
      projectId?: string;
      /**
       * What changed, relative to the folder; `.git/HEAD` when its
       * branch moved. Absent when there were too many to list.
       */
      paths?: Array<string>;
    }
  | {
      type: "extensionHookCall";
      callId: string;
      extensionId: string;
      /**
       * The [`CodeHookRegistration`] to run.
       */
      registrationId: string;
      input: HookInput;
    }
  | { type: "externalDelta"; threadId: string; messageId: string; text: string; replace: boolean }
  | {
      type: "runtimeSetup";
      /**
       * e.g. `uv`.
       */
      runtime: string;
      /**
       * Who needs it; `None` for a project's own hook or a retry from Settings.
       */
      extensionId: string | null;
      phase: RuntimeSetupPhase;
      received: number;
      /**
       * 0 when unknown.
       */
      total: number;
      /**
       * Set when `phase` is `failed`.
       */
      error: string | null;
    }
  | { type: "runnerStatus"; runner: RunnerSummary }
  | { type: "presence"; runner: string; entries: Array<PresenceEntry> }
  | { type: "projectEvent"; runner: string; envelope: ProjectEnvelope }
  | {
      type: "waiting";
      runner: string;
      projectId: string;
      device: string;
      /**
       * The invite's label for them.
       */
      label: string;
      /**
       * The role the invite grants.
       */
      role: Role;
      /**
       * The six-digit verification code, as `482 913`.
       */
      code: string;
      /**
       * When the entry lapses.
       */
      expires: number;
      /**
       * For another device of an existing member: whose it is.
       */
      member?: string;
      /**
       * That member is you: one of your own devices, which you expect.
       */
      yours?: boolean;
    }
  | { type: "waitingEnded"; runner: string; projectId: string; device: string }
  | { type: "turnOffer"; runner: string; agentId: string; turn: number; reason: TurnOfferReason }
  | {
      type: "hostNotice";
      runner: string;
      kind: HostNoticeKind;
      projectId?: string;
      projectName?: string;
      /**
       * Who did it, by their label on the host.
       */
      by?: string;
    };

/**
 * What a shared host did that ended this device's access, or its session.
 */
export type HostNoticeKind = "removed" | "unshared" | "disconnected";

/**
 * A runner threads can run on, and how the desktop's link to it is doing.
 */
export type RunnerSummary = {
  id: string;
  name: string;
  /**
   * Empty for the local runner.
   */
  url: string;
  local: boolean;
  /**
   * New threads go here unless told otherwise.
   */
  isDefault: boolean;
  state: RunnerState;
  /**
   * Why it's unreachable or refused us.
   */
  error?: string;
  /**
   * A runner of your own, or a host someone shared projects from.
   */
  kind: RunnerKind;
  /**
   * Who you are on a shared host.
   */
  you?: MemberInfo;
  /**
   * The projects shared on it: with you, on a shared host; by you, on
   * this Mac or a runner of your own.
   */
  projects?: Array<SharedProjectRef>;
  /**
   * The runner profile it was set up with, as the runner names it.
   */
  profile?: string;
  /**
   * `true` when the host says it runs in a container or VM used for
   * nothing else; absent otherwise.
   */
  sandboxed?: boolean;
};

/**
 * A shared project, as the runner list names it.
 */
export type SharedProjectRef = { id: string; name: string };

export type RunnerKind = "own" | "shared";

export type RunnerState =
  "connected" | "connecting" | "unreachable" | "authFailed" | "signInAgain" | "disconnected";

export type RuntimeSetupPhase = "downloading" | "ready" | "failed";

export type ChangedFile = {
  path: string;
  status: FileStatus;
  additions: number;
  deletions: number;
};

/**
 * How a file changed; copies count as added and type changes as modified.
 */
export type FileStatus = "added" | "modified" | "deleted" | "renamed";

export type FileVersions = {
  path: string;
  /**
   * Content at the thread's base commit; empty for new files.
   */
  original: string;
  /**
   * Content in the working tree; empty for deleted files.
   */
  modified: string;
};

/**
 * A folder in the threads sidebar, for grouping a project's threads. Nests
 * through `parent_id`; `order` sorts it among its siblings.
 */
export type ThreadFolder = { id: string; name: string; parentId: string | null; order: number };

/**
 * Outcome of an on-demand auto-group pass on a project's threads.
 */
export type AutoGroupResult = { moved: number; foldersCreated: number };

/**
 * What every agent in a project knows about it up front.
 */
export type ProjectContext = {
  text: string;
  updatedAt: number;
  /**
   * The agent that last built it; `None` when the user wrote it.
   */
  agentId: string | null;
  /**
   * The project commit it describes; changes since then may call for an update.
   */
  baseSha: string | null;
  /**
   * Why it was last updated automatically, fitting "Updated after …":
   * "merging `muon/fix-tabs`". `None` for builds and the user's edits.
   */
  reason: string | null;
  /**
   * Who wrote it by hand in a shared project: their member id there.
   * Absent for agents' builds and outside shared projects.
   */
  by?: string;
};

/**
 * Where a project memory entry is kept: `MEMORY.md` in the project's
 * checkout, which teammates see, or this user's own copy under `~/.muon`.
 */
export type MemoryScope = "shared" | "private";

/**
 * A project's memory: facts and preferences people or agents chose to keep.
 */
export type ProjectMemory = {
  /**
   * The entries of `MEMORY.md` in the project's checkout, in file order.
   */
  shared: Array<string>;
  /**
   * This user's own entries for the project.
   */
  private: Array<string>;
};

/**
 * Where a skill comes from. Earlier wins a name clash, except that an
 * installed extension's skill that loses one stays as `<extension>:<name>`.
 */
export type SkillOrigin = "project" | "personal" | "extension";

/**
 * Where a skill is turned off (`skills.disabled`, `skills.disabledInProjects`).
 */
export type SkillDisabled = "project" | "everywhere";

/**
 * One skill, as the Skills panel and the composer's `/` menu show it.
 */
export type SkillInfo = {
  /**
   * What agents and `/` call it: `<extension>:<name>` for an extension's
   * skill that lost a name clash.
   */
  name: string;
  description: string;
  origin: SkillOrigin;
  /**
   * The folder it's in, for people: `.muon/skills`, `~/.claude/skills`,
   * or for an extension's skill the extension's name.
   */
  folder: string;
  /**
   * The extension it comes with.
   */
  extensionId?: string;
  /**
   * Its `SKILL.md`, absolute.
   */
  path: string;
  /**
   * The `SKILL.md` of the skill of the same name that agents get instead.
   */
  shadowedBy?: string;
  /**
   * Turned off, and where.
   */
  disabled?: SkillDisabled;
  /**
   * Its folder holds scripts an agent can run.
   */
  hasScripts: boolean;
  /**
   * Only people start it, with `/name` (`disable-model-invocation`).
   */
  userOnly: boolean;
  /**
   * Offered after `/` (`user-invocable`, on unless the skill says otherwise).
   */
  slash: boolean;
  /**
   * What to type after `/name`, e.g. `[issue-number]` (`argument-hint`).
   */
  argumentHint?: string;
};

/**
 * The skills of a project: its own, the user's and its extensions', in
 * that order, with the ones that lose a name clash included and marked.
 */
export type SkillList = {
  skills: Array<SkillInfo>;
  /**
   * A shared project: its turns use the host's project and extension
   * skills, never anyone's personal ones (multiplayer protocol §9.5).
   */
  shared: boolean;
  /**
   * Where new project skills go (`.muon/skills` in the checkout); absent
   * for a project someone else shares.
   */
  projectFolder?: string;
  /**
   * Where new personal skills go (`~/.muon/skills`).
   */
  personalFolder: string;
};

export type ArtifactFile = {
  /**
   * Always starts with [`ARTIFACT_PREFIX`].
   */
  path: string;
  bytes: number;
  modifiedAt: number;
};

export type SearchHit = { path: string; line: number; text: string };

export type SearchOptions = { regex: boolean; caseSensitive: boolean };

export type Settings = {
  hasApiKey: boolean;
  defaults: AgentOptions;
  /**
   * The user has confirmed their defaults (first-run onboarding is done).
   */
  onboarded: boolean;
};

/**
 * One setting, declared once in `preferences.rs`.
 */
export type SettingSpec = {
  /**
   * Dotted key as written in settings.json, e.g. `agent.defaultMode`.
   */
  key: string;
  category: string;
  title: string;
  description: string;
  kind: SettingKind;
  default: JsonValue;
  appliesTo: AppliesTo;
  /**
   * The extension that declares this setting; `None` for core settings.
   * Its `category` is then the extension's display name.
   */
  extensionId: string | null;
};

export type SettingKind =
  | { type: "boolean" }
  | { type: "integer"; min: number | null; max: number | null }
  | { type: "number"; min: number | null; max: number | null }
  | { type: "string"; multiline: boolean }
  | { type: "enum"; options: Array<EnumOption>; open: boolean }
  | { type: "stringList" }
  | { type: "json" };

export type EnumOption = { value: string; label: string; description: string };

export type AppliesTo = "engine" | "ui";

export type Preferences = {
  path: string;
  /**
   * The file's raw text, for the JSON editor.
   */
  text: string;
  /**
   * Effective value of every known setting.
   */
  values: { [key in string]: JsonValue };
  specs: Array<SettingSpec>;
  /**
   * Ignored entries in the file, as readable messages.
   */
  problems: Array<string>;
  /**
   * Settings the organization locked (managed.json): shown with a lock,
   * and refused by `set_preference`.
   */
  locked: Array<string>;
};

export type MessageMode = "steer" | "queue";

/**
 * A file the user attached to a message, as the UI sends it.
 */
export type AttachmentUpload = {
  name: string;
  /**
   * The file, base64. Saved unchanged.
   */
  data: string;
  /**
   * Images only: the copy the model sees, base64. The UI fits every image it
   * can decode to the model's limits (long edge ≤ 2000 px, ≤ 5 MB of base64);
   * an image without one is attached as a plain file.
   */
  modelImage: string | null;
};

/**
 * A file attached to a user message, saved with the thread's artifacts.
 */
export type Attachment = {
  /**
   * The file's name as the user attached it.
   */
  name: string;
  /**
   * Where it was saved, e.g. `artifact:attachments/logo.png`.
   */
  path: string;
  kind: AttachmentKind;
  bytes: number;
};

export type AttachmentKind = "image" | "pdf" | "text" | "file";

export type Widget = {
  id: string;
  title: string | null;
  /**
   * Shown in the thread's pinned bar instead of the transcript.
   */
  pinned: boolean;
  /**
   * The agent is waiting for the user to submit it.
   */
  waiting: boolean;
  body: Array<WidgetNode>;
  /**
   * Increases with every update of the same widget.
   */
  version: number;
};

export type WidgetSize = "sm" | "md" | "lg";

export type WidgetTone = "default" | "muted" | "success" | "warning" | "danger";

export type ButtonStyle = "primary" | "secondary" | "ghost";

export type WidgetChoiceOption = { label: string; description: string | null };

export type WidgetNode =
  | { type: "row"; gap: WidgetSize | null; children: Array<WidgetNode> }
  | { type: "column"; gap: WidgetSize | null; children: Array<WidgetNode> }
  | { type: "card"; title: string | null; children: Array<WidgetNode> }
  | { type: "divider" }
  | { type: "text"; text: string; size: WidgetSize | null; tone: WidgetTone | null }
  | { type: "stat"; label: string; value: string; change: string | null }
  | { type: "badge"; text: string; tone: WidgetTone | null }
  | { type: "list"; items: Array<string>; ordered: boolean | null }
  | { type: "table"; columns: Array<string>; rows: Array<Array<string>> }
  | { type: "code"; text: string; language: string | null }
  | { type: "progress"; value: number; label: string | null }
  | { type: "image"; src: string; alt: string | null }
  | { type: "preview"; target: string; height: number | null }
  | {
      type: "choice";
      id: string;
      label: string | null;
      options: Array<WidgetChoiceOption>;
      multiple: boolean | null;
      value: Array<string> | null;
    }
  | { type: "toggle"; id: string; label: string; value: boolean | null }
  | {
      type: "slider";
      id: string;
      label: string;
      min: number;
      max: number;
      step: number | null;
      value: number | null;
      unit: string | null;
    }
  | { type: "select"; id: string; label: string; options: Array<string>; value: string | null }
  | {
      type: "text_input";
      id: string;
      label: string;
      placeholder: string | null;
      multiline: boolean | null;
      value: string | null;
    }
  | {
      type: "button";
      label: string;
      style: ButtonStyle | null;
      icon: string | null;
      action: WidgetAction;
    };

export type WidgetAction =
  | { kind: "open_url"; url: string }
  | { kind: "open_file"; path: string; line: number | null }
  | { kind: "open_artifact"; path: string }
  | { kind: "run"; command: string }
  | { kind: "copy"; text: string }
  | { kind: "send"; message: string }
  | { kind: "submit" };

export type Task = {
  id: number;
  title: string;
  detail: string | null;
  status: TaskStatus;
  /**
   * The outcome, or what it's blocked on.
   */
  note: string | null;
};

export type TaskStatus = "pending" | "in_progress" | "done" | "blocked" | "cancelled";

export type TaskEditor = "user" | "agent";

/**
 * One edit to a task list. A batch applies in order, all or nothing.
 */
export type TaskOp =
  | { op: "set"; tasks: Array<NewTask> }
  | { op: "add"; title: string; detail?: string; status?: TaskStatus; before?: number }
  | {
      op: "update";
      id: number;
      title?: string;
      detail?: string;
      status?: TaskStatus;
      note?: string;
    }
  | { op: "remove"; id: number }
  | { op: "move"; id: number; before?: number };

export type NewTask = { title: string; detail?: string; status?: TaskStatus; note?: string };

/**
 * Where an installed extension came from.
 */
export type ExtensionSource =
  | { kind: "bundled" }
  | {
      kind: "marketplace";
      /**
       * The [`MarketplaceSource`] id.
       */
      sourceId: string;
      /**
       * The source's URL at install time, kept in case the source is removed.
       */
      url: string;
      sha256: string;
    }
  | { kind: "file"; path: string; sha256: string }
  | { kind: "folder"; path: string }
  | { kind: "dev"; path: string }
  | { kind: "managed" };

export type ExtensionStatus = "active" | "disabled" | "error" | "incompatible" | "missing";

export type ProjectOverride = "enabled" | "disabled";

export type RuntimeProblem = {
  at: number;
  /**
   * e.g. `mcpServers.fetch` or `panels.meter`.
   */
  contribution: string;
  message: string;
};

export type ExtensionUpdate = {
  version: string;
  /**
   * Permission ids the update adds; non-empty means it needs consent.
   */
  newPermissions: Array<string>;
};

export type ExtensionSummary = {
  id: string;
  version: string;
  displayName: string;
  description: string;
  /**
   * `lucide:<name>`, or the icon file as a `data:` URL.
   */
  icon: string | null;
  categories: Array<string>;
  source: ExtensionSource;
  status: ExtensionStatus;
  enabledGlobally: boolean;
  /**
   * The asked-about project's override, if it has one.
   */
  projectOverride: ProjectOverride | null;
  /**
   * Load errors, each naming the field, e.g. `contributes.themes[0].id: …`.
   */
  problems: Array<string>;
  /**
   * The last 20 runtime failures, oldest first.
   */
  runtimeProblems: Array<RuntimeProblem>;
  update: ExtensionUpdate | null;
  /**
   * When a dev extension was last (re)loaded; `None` for other sources.
   */
  reloadedAt: number | null;
  /**
   * A dev extension's capability ids the user hasn't approved; it's off
   * until they are (`InstallRequest::Dev` asks again).
   */
  pendingPermissions: Array<string>;
  /**
   * Listed in the organization's managed.json: installed for the user,
   * and not uninstallable while listed.
   */
  byOrganization: boolean;
  /**
   * The kinds of contribution it makes, by their manifest `contributes`
   * keys (`externalAgents`, `themes`, …), for the Contributes filter.
   */
  contributes: Array<string>;
  /**
   * Set while one of its guard hooks can't run, until one runs again.
   */
  guardOff: GuardOff | null;
};

/**
 * Why an extension's guard hooks (hooks with `failClosed`) can't run.
 * Meanwhile the calls they guard are blocked and the rest run unchecked.
 */
export type GuardOff = {
  /**
   * Short, for a one-line notice: "node isn't installed".
   */
  reason: string;
  /**
   * The managed runtime that would fix it (`setup_runtime`), if any.
   */
  runtime: string | null;
};

/**
 * Everything the Extensions view lists, for one project or none.
 */
export type ExtensionList = {
  generation: number;
  /**
   * Only bundled extensions are loaded.
   */
  safeMode: boolean;
  /**
   * Installed, dev and bundled extensions, sorted by display name.
   */
  extensions: Array<ExtensionSummary>;
  /**
   * Ids the project's `.muon/extensions.json` recommends, installed or not.
   */
  recommended: Array<string>;
};

/**
 * How far a capability reaches, for grouping consent by risk. Every group
 * but `low` is high risk and gets the "Install it only if you trust …" notice.
 */
export type CapabilityGroup = "agents" | "code" | "data" | "muon" | "low";

/**
 * One thing an extension can do, in plain words, e.g. "Runs before every
 * `bash` command and can block it or change it".
 */
export type Capability = {
  /**
   * The permission id it comes from (see §18), e.g. `mcp:fetch`,
   * `hooks:PreToolUse` or `network:https://api.acme.dev`.
   */
  id: string;
  group: CapabilityGroup;
  text: string;
  /**
   * Exact command lines, matchers or hosts, shown under the sentence.
   */
  detail: string | null;
  /**
   * In an update's plan, for a capability the installed version has
   * with other details: what `detail` was.
   */
  previousDetail?: string;
};

export type ExtensionDetail = {
  /**
   * Markdown.
   */
  readme: string | null;
  /**
   * Markdown.
   */
  changelog: string | null;
  /**
   * What it can do, as the consent dialog showed it.
   */
  capabilities: Array<Capability>;
  contributions: ContributionSummary;
  id: string;
  version: string;
  displayName: string;
  description: string;
  /**
   * `lucide:<name>`, or the icon file as a `data:` URL.
   */
  icon: string | null;
  categories: Array<string>;
  source: ExtensionSource;
  status: ExtensionStatus;
  enabledGlobally: boolean;
  /**
   * The asked-about project's override, if it has one.
   */
  projectOverride: ProjectOverride | null;
  /**
   * Load errors, each naming the field, e.g. `contributes.themes[0].id: …`.
   */
  problems: Array<string>;
  /**
   * The last 20 runtime failures, oldest first.
   */
  runtimeProblems: Array<RuntimeProblem>;
  update: ExtensionUpdate | null;
  /**
   * When a dev extension was last (re)loaded; `None` for other sources.
   */
  reloadedAt: number | null;
  /**
   * A dev extension's capability ids the user hasn't approved; it's off
   * until they are (`InstallRequest::Dev` asks again).
   */
  pendingPermissions: Array<string>;
  /**
   * Listed in the organization's managed.json: installed for the user,
   * and not uninstallable while listed.
   */
  byOrganization: boolean;
  /**
   * The kinds of contribution it makes, by their manifest `contributes`
   * keys (`externalAgents`, `themes`, …), for the Contributes filter.
   */
  contributes: Array<string>;
  /**
   * Set while one of its guard hooks can't run, until one runs again.
   */
  guardOff: GuardOff | null;
};

/**
 * Everything an extension contributes, for its Contributions tab.
 */
export type ContributionSummary = {
  skills: Array<SkillContribution>;
  instructions: Array<InstructionContribution>;
  writingStyles: Array<WritingStyleContribution>;
  providers: Array<ProviderContribution>;
  mcpServers: Array<McpServerContribution>;
  commands: Array<CommandContribution>;
  settings: Array<SettingSpec>;
  themes: Array<ThemeContribution>;
  editorThemes: Array<EditorThemeContribution>;
  previews: Array<PreviewContribution>;
  panels: Array<PanelContribution>;
  permissionPresets: Array<PresetContribution>;
  layoutProfiles: Array<LayoutProfileContribution>;
  sharingPresets: Array<SharingPreset>;
  teams: Array<TeamInfo>;
  runnerProfiles: Array<RunnerProfile>;
  composerActions: Array<ComposerAction>;
  taskListActions: Array<TaskListAction>;
  statusItems: Array<StatusItem>;
  menus: Array<MenuContribution>;
  threadMarks: Array<ThreadMarkContribution>;
  hooks: Array<HookContribution>;
  externalAgents: Array<ExternalAgentContribution>;
  main: MainContribution | null;
};

export type SkillContribution = { name: string; description: string };

export type InstructionRole = "thread" | "subagent";

export type InstructionContribution = {
  id: string;
  roles: Array<InstructionRole>;
  /**
   * The condition in words, e.g. "when Accessibility notes is on".
   */
  when: string | null;
  text: string;
};

export type WritingStyleContribution = {
  /**
   * Qualified: `<extensionId>/<styleId>`, the `building.writingStyle` value.
   */
  id: string;
  title: string;
  description: string;
};

export type ProviderContribution = {
  id: string;
  name: string;
  /**
   * Model labels from the definition file.
   */
  models: Array<string>;
};

export type McpTransport = "stdio" | "http";

export type McpServerContribution = {
  /**
   * The server key, after any rename for a clash (`<extName>_<server>`).
   */
  name: string;
  transport: McpTransport;
  /**
   * The full command line for stdio, or the URL for HTTP.
   */
  target: string;
  readOnlyTools: Array<string>;
};

/**
 * An agent outside Muon that the extension lets the user @-mention
 * (docs/external-agents.md §5), with its URL as written.
 */
export type ExternalAgentContribution = {
  /**
   * Its own id, without the extension's.
   */
  id: string;
  name: string;
  description: string;
  url: string;
  /**
   * The host shared conversations are sent to.
   */
  source: string;
  share: ShareMode;
};

/**
 * One MCP server a project's threads get, from an active extension or the
 * project's own `.mcp.json`, for the project overview and extension pages.
 */
export type McpServerStatus = {
  /**
   * The server key; tools are `mcp__<name>__<tool>`.
   */
  name: string;
  /**
   * `None` for a server from the project's own files.
   */
  extensionId: string | null;
  transport: McpTransport;
  /**
   * The full command line for stdio, or the URL for HTTP: what approval covers.
   */
  target: string;
  /**
   * For a project server, the rest of what approval covers: every header
   * and env entry, naming the environment variables it sends and where.
   */
  details: Array<McpServerDetail>;
  state: McpServerState;
};

/**
 * One line of what a project MCP server's approval covers.
 */
export type McpServerDetail = {
  /**
   * E.g. "Header Authorization: Bearer ${API_KEY}: sends the value of $API_KEY to example.com".
   */
  text: string;
  /**
   * It sends one of Muon's own credentials (a provider key).
   */
  warning: boolean;
};

/**
 * Where an added MCP server goes: the project's `.mcp.json`, or `user.mcp`,
 * the extension Muon keeps for servers every project gets.
 */
export type McpScope = "project" | "allProjects";

/**
 * An MCP server to add (`add_mcp_server`). `server` is a Claude Code
 * `.mcp.json` entry; its env and header values may name secrets as
 * `${secret:NAME}`, whose values are in `secrets` and are saved only in
 * `config.json`.
 */
export type McpServerAdd = {
  name: string;
  server: JsonValue;
  scope: McpScope;
  secrets: { [key in string]: string };
};

/**
 * An agent's `add_mcp_server` call. It never carries secret values: the
 * user types those into the card.
 */
export type McpServerProposal = {
  id: string;
  name: string;
  server: JsonValue;
  scope: McpScope;
  /**
   * Why the agent wants it, in its words.
   */
  reason: string;
  /**
   * Each header and env entry, naming the variables and secrets it sends and where.
   */
  details: Array<McpServerDetail>;
};

export type McpServerState =
  | { kind: "needsApproval" }
  | { kind: "denied" }
  | { kind: "invalid"; message: string }
  | { kind: "stopped" }
  | { kind: "running"; tools: Array<string> }
  | {
      kind: "failed";
      message: string;
      /**
       * The end of what it printed to stderr.
       */
      stderr: string;
    };

export type CommandContribution = {
  /**
   * Qualified: `<extensionId>.<id>`.
   */
  id: string;
  extensionId: string;
  title: string;
  /**
   * Defaults to the extension's display name. ⌘K shows "<category>: <title>".
   */
  category: string;
  /**
   * `lucide:<name>`.
   */
  icon: string | null;
  action: CommandAction;
  /**
   * Shown only while this holds: a `when` clause over context keys like
   * `thread.hasBranch` (`src/features/extensions/contributions/when.ts`).
   */
  when?: string;
  /**
   * For a `prompt` command: the name the composer offers it under after
   * `/`, next to skills. Picking it puts its text in the composer.
   */
  slash?: string;
};

/**
 * The context menus an extension may add items to.
 */
export type MenuKind = "thread" | "file" | "tab" | "folder";

/**
 * An item in one of Muon's context menus. Muon draws it; choosing it runs
 * the extension's command for what was right-clicked.
 */
export type MenuContribution = {
  extensionId: string;
  menu: MenuKind;
  /**
   * A qualified command id.
   */
  command: string;
  /**
   * The command's title and icon.
   */
  title: string;
  icon: string | null;
  /**
   * Shown only while this holds, and the command's own `when`.
   */
  when?: string;
};

/**
 * A mark an extension may show on thread rows (`muon.ui.setThreadMark`),
 * drawn by Muon from a declared icon.
 */
export type ThreadMarkContribution = {
  extensionId: string;
  id: string;
  /**
   * `lucide:<name>`.
   */
  icon: string;
  tooltip: string;
};

/**
 * What choosing a command does. Only `shell` goes through the engine
 * (`extension_run_command`); the UI handles the others itself.
 */
export type CommandAction =
  | {
      kind: "shell";
      command: string;
      cwd: CommandCwd;
      /**
       * Show the command line and ask before running it.
       */
      confirm: boolean;
    }
  | {
      kind: "prompt";
      text: string;
      /**
       * `false` puts the text in the composer for editing instead.
       */
      send: boolean;
    }
  | { kind: "panel"; panel: string }
  | { kind: "code"; name: string };

export type CommandCwd = "thread" | "project";

export type ThemeContribution = {
  /**
   * Qualified: `<extensionId>/<themeId>`, the `appearance.colorTheme` value.
   */
  id: string;
  extensionId: string;
  title: string;
  light: ThemeVariant | null;
  dark: ThemeVariant | null;
};

/**
 * Validated colors. A token that's missing falls back to Muon's own.
 */
export type ThemeVariant = {
  /**
   * CSS color tokens (`background`, `status-working`, `agent-3`, …).
   */
  colors: { [key in string]: string };
  /**
   * Monaco palette entries, hex only.
   */
  editor: { [key in string]: string };
};

export type ThemeAppearance = "light" | "dark";

/**
 * How an editor theme file is written, detected by the engine.
 */
export type EditorThemeFormat = "monaco" | "vscode";

export type EditorThemeContribution = {
  /**
   * Qualified: `<extensionId>/<themeId>`, an `editor.theme` value.
   */
  id: string;
  extensionId: string;
  title: string;
  appearance: ThemeAppearance;
  format: EditorThemeFormat;
  /**
   * The validated file without comments, reduced to the keys its format
   * uses (Monaco: base, inherit, rules, colors; VS Code: type, colors,
   * tokenColors).
   */
  theme: JsonValue;
};

export type ComposerAction = {
  extensionId: string;
  /**
   * A qualified command id.
   */
  command: string;
  /**
   * `lucide:<name>`; defaults to the command's icon.
   */
  icon: string | null;
};

/**
 * A button next to an agent's task list, above its composer. It runs a
 * `panel` or `code` command for that agent: the panel opens with
 * `params: { agentId }`, the code command gets `args: { agentId }`.
 */
export type TaskListAction = {
  extensionId: string;
  /**
   * A qualified command id.
   */
  command: string;
  /**
   * The button's text; defaults to the command's title.
   */
  title: string;
  /**
   * `lucide:<name>`; defaults to the command's icon.
   */
  icon: string | null;
};

/**
 * Text in the title bar, set at runtime with `muon.ui.setStatus`.
 */
export type StatusItem = {
  extensionId: string;
  id: string;
  tooltip: string;
  /**
   * A qualified command id, run on click.
   */
  command: string | null;
};

/**
 * The built-in renderers a mapping can point a file type at.
 */
export type BuiltinPreview = "markdown" | "html" | "svg" | "mermaid" | "image" | "code";

export type PreviewPriority = "default" | "option";

export type PreviewContribution =
  | {
      form: "mapping";
      extensionId: string;
      /**
       * Matched against the end of the file name, e.g. `mdc` or `stats.json`.
       */
      extensions: Array<string>;
      as: BuiltinPreview;
      /**
       * For `code`: the Monaco language id.
       */
      language: string | null;
    }
  | {
      form: "code";
      extensionId: string;
      id: string;
      title: string;
      extensions: Array<string>;
      /**
       * A `muon-ext:` URL.
       */
      entry: string;
      priority: PreviewPriority;
    };

export type PanelScope = "global" | "project" | "thread";

/**
 * Where a panel belongs in the workspace, besides wherever the user drags it.
 */
export type PanelPlacement = "sidebar" | "bottom" | "center";

export type PanelContribution = {
  extensionId: string;
  id: string;
  title: string;
  /**
   * `lucide:<name>`.
   */
  icon: string | null;
  /**
   * A `muon-ext:` URL.
   */
  entry: string;
  scope: PanelScope;
  placement: PanelPlacement | null;
};

export type Activation = "lazy" | "startup";

/**
 * An extension's hidden background page.
 */
export type MainContribution = {
  extensionId: string;
  /**
   * A `muon-ext:` URL.
   */
  entry: string;
  activation: Activation;
};

export type PresetContribution = {
  id: string;
  title: string;
  description: string;
  /**
   * "Always allow" command patterns.
   */
  commands: Array<string>;
  allowEdits: boolean;
  /**
   * The project overview suggests the preset when this file exists.
   */
  detectFile: string | null;
};

/**
 * A preset whose `detect` file exists in the asked-about project.
 */
export type PresetSuggestion = {
  extensionId: string;
  presetId: string;
  title: string;
  description: string;
};

/**
 * The effective set's UI contributions for one project (or none), as the
 * UI consumes them. Engine-side contributions (skills, instructions,
 * providers, MCP servers, settings) don't appear here.
 */
export type UiContributions = {
  generation: number;
  themes: Array<ThemeContribution>;
  editorThemes: Array<EditorThemeContribution>;
  commands: Array<CommandContribution>;
  composerActions: Array<ComposerAction>;
  taskListActions: Array<TaskListAction>;
  statusItems: Array<StatusItem>;
  previews: Array<PreviewContribution>;
  panels: Array<PanelContribution>;
  mains: Array<MainContribution>;
  presetSuggestions: Array<PresetSuggestion>;
  layoutProfiles: Array<LayoutProfileContribution>;
  /**
   * Ids of the profiles whose `detect` files exist in the asked-about
   * project, in the order the profiles are listed.
   */
  layoutSuggestions: Array<string>;
  /**
   * Presets for the share dialog, in the order extensions list them.
   */
  sharingPresets: Array<SharingPreset>;
  menus: Array<MenuContribution>;
  threadMarks: Array<ThreadMarkContribution>;
  /**
   * Extension id to its granted permission ids, for the frame bridge.
   */
  granted: { [key in string]: Array<string> };
};

/**
 * What to install, for `extension_plan_install`.
 */
export type InstallRequest =
  | {
      kind: "marketplace";
      id: string;
      /**
       * A [`MarketplaceSource`] id. `None`: the installed extension's own
       * source, or else the first enabled source that has it.
       */
      source: string | null;
      /**
       * `None`: the newest version compatible with this Muon.
       */
      version: string | null;
    }
  | { kind: "file"; path: string }
  | { kind: "folder"; path: string }
  | { kind: "dev"; path: string };

/**
 * What an install would do, for the consent dialog. Valid for 10 minutes.
 */
export type InstallPlan = {
  planId: string;
  id: string;
  displayName: string;
  /**
   * Who the consent dialog asks the user to trust. `id` is the part of
   * the extension id before the dot; `verified` comes from the
   * marketplace and is false for files and folders.
   */
  publisher: MarketplacePublisher;
  version: string;
  /**
   * Bytes to download (or copy).
   */
  size: number;
  /**
   * The source it will be recorded with; carries the sha256 to show.
   */
  source: ExtensionSource;
  /**
   * Everything it can do, grouped by risk in the dialog.
   */
  capabilities: Array<Capability>;
  /**
   * Capability ids not granted to an installed version, to highlight.
   * Empty means no dialog.
   */
  newPermissions: Array<string>;
  /**
   * The installed version this replaces.
   */
  replaces: string | null;
};

export type InstallPhase = "downloading" | "verifying" | "installing" | "done" | "failed";

/**
 * The outcome of a `shell` command.
 */
export type ExtensionCommandOutput = {
  /**
   * `None` when it was killed (timeout or signal).
   */
  exitCode: number | null;
  /**
   * Stdout and stderr, interleaved, truncated from the front.
   */
  output: string;
  timedOut: boolean;
};

/**
 * A code extension's storage call (`muon.storage`), at most 1 MB per extension.
 */
export type StorageOp =
  | { op: "get"; key: string }
  | { op: "set"; key: string; value: JsonValue }
  | { op: "delete"; key: string }
  | { op: "keys" };

/**
 * A code extension's `muon.net.fetch`, allowed only to granted origins.
 */
export type FetchRequest = {
  url: string;
  /**
   * Defaults to GET.
   */
  method?: string | null;
  headers?: { [key in string]: string };
  body?: string | null;
};

export type FetchResponse = { status: number; headers: { [key in string]: string }; text: string };

/**
 * A code extension's call that reads or acts on agents (`muon.agents.*`),
 * for `extension_agents`. The engine checks the permission each one needs:
 * `tasks` needs `agents:read`, `send` and `startThread` need
 * `agents:write`, `rename`, `archive`, `moveToFolder` and `pin` need
 * `threads:organize`, the rest `agents:control`. None of them deletes, and
 * none puts an agent in Full auto.
 */
export type ExtensionAgentCall =
  | { method: "send"; agentId: string; text: string; mode?: MessageMode | null }
  | {
      method: "startThread";
      projectId: string;
      prompt: string;
      /**
       * Defaults to the user's default model.
       */
      model?: string | null;
      /**
       * A branch or commit its worktree starts at, instead of the
       * project's checkout.
       */
      base?: string | null;
      /**
       * The folder it goes in, as names from the top level; found
       * (ignoring case) or made.
       */
      folder?: Array<string> | null;
      /**
       * Ask or Auto-edit; Full auto is refused. Defaults to the
       * project's default mode.
       */
      mode?: PermissionMode | null;
    }
  | { method: "stop"; agentId: string }
  | { method: "resume"; agentId: string }
  | { method: "fork"; agentId: string; turn: number }
  | { method: "answerQuestion"; requestId: string; answers: Array<QuestionAnswer> | null }
  | { method: "resolvePermission"; requestId: string; decision: PermissionDecision }
  | {
      method: "configure";
      agentId: string;
      /**
       * Only the fields to change.
       */
      options: Partial<AgentOptions>;
    }
  | { method: "tasks"; agentId: string }
  | { method: "editTasks"; agentId: string; ops: Array<TaskOp> }
  | { method: "rename"; agentId: string; title: string }
  | { method: "archive"; agentId: string; archived: boolean }
  | { method: "moveToFolder"; agentId: string; folder: Array<string> | null }
  | { method: "pin"; agentId: string; pinned: boolean };

export type MarketplaceSource = {
  id: string;
  name: string;
  /**
   * The base URL that `index.json` and relative paths resolve against.
   */
  url: string;
  enabled: boolean;
};

export type MarketplaceSourceSummary = {
  /**
   * From the last index fetched; `None` before the first fetch.
   */
  extensionCount: number | null;
  fetchedAt: number | null;
  /**
   * Why the last fetch failed; the cached index stays in use.
   */
  error: string | null;
  id: string;
  name: string;
  /**
   * The base URL that `index.json` and relative paths resolve against.
   */
  url: string;
  enabled: boolean;
};

export type MarketplaceSort = "relevance" | "downloads" | "updated" | "name" | "rating";

/**
 * A source's star rating summary for one extension. Sources differ, so
 * each entry carries its own source's.
 */
export type MarketplaceRating = {
  /**
   * 1 to 5, to one decimal.
   */
  average: number;
  count: number;
};

/**
 * Another source's rating of the same extension.
 */
export type SourceRating = {
  /**
   * The [`MarketplaceSource`] id.
   */
  source: string;
  rating: MarketplaceRating;
};

/**
 * A search over every enabled source: static sources' cached indexes and
 * the servers of sources with the search API, merged into one list. Empty
 * text with the default sort lists featured entries first.
 */
export type MarketplaceQuery = {
  text?: string;
  category?: string | null;
  /**
   * Only entries that contribute at least one of these kinds, by their
   * manifest `contributes` keys (`externalAgents`, `themes`, …). Empty:
   * no filter.
   */
  contributes?: Array<string>;
  /**
   * Only this [`MarketplaceSource`] id.
   */
  source?: string | null;
  installedOnly?: boolean;
  compatibleOnly?: boolean;
  sort?: MarketplaceSort;
  /**
   * Where to continue: the previous page's
   * [`MarketplaceResults::next_cursor`]. `None`: the first page.
   */
  cursor?: string | null;
  /**
   * Entries per page: 50 when `None`, at most 200. A refresh can ask for
   * everything already shown in one page.
   */
  pageSize?: number | null;
};

export type MarketplaceResults = {
  entries: Array<MarketplaceEntry>;
  /**
   * Matches across all pages and sources.
   */
  total: number;
  /**
   * Pass as [`MarketplaceQuery::cursor`] for the next page; `None` on the
   * last page. Opaque.
   */
  nextCursor: string | null;
};

export type MarketplacePublisher = { id: string; displayName: string; verified: boolean };

/**
 * One extension in one source. The same id in two sources is two entries.
 */
export type MarketplaceEntry = {
  id: string;
  /**
   * The [`MarketplaceSource`] id it's listed in.
   */
  source: string;
  displayName: string;
  description: string;
  publisher: MarketplacePublisher;
  categories: Array<string>;
  keywords: Array<string>;
  /**
   * `lucide:<name>`, or the cached icon as a `data:` URL.
   */
  icon: string | null;
  downloads: number;
  /**
   * RFC 3339.
   */
  updatedAt: string;
  /**
   * The newest version this Muon can run, else the newest version.
   */
  latest: string;
  /**
   * Whether any version can run on this Muon.
   */
  compatible: boolean;
  /**
   * The installed version, if any.
   */
  installed: string | null;
  /**
   * The source lists it under `featured`.
   */
  featured: boolean;
  /**
   * `latest`'s permission ids.
   */
  permissions: Array<string>;
  /**
   * `latest`'s contribution counts, e.g. `{"themes": 1}`.
   */
  contributes: { [key in string]: number };
  /**
   * `latest`'s skills, when the source lists them (marketplace protocol
   * §3.3 `skills`).
   */
  skills?: Array<SkillContribution>;
  /**
   * The source's star rating; `None` when it has none or doesn't rate.
   */
  rating: MarketplaceRating | null;
};

export type MarketplaceVersion = {
  version: string;
  /**
   * The `engines.muon` range.
   */
  engines: string;
  compatible: boolean;
  /**
   * RFC 3339.
   */
  publishedAt: string;
  size: number;
  /**
   * Withdrawn by its publisher: never installed, but still listed.
   */
  yanked: boolean;
};

export type MarketplaceDetail = {
  /**
   * Newest first.
   */
  versions: Array<MarketplaceVersion>;
  readme: string | null;
  changelog: string | null;
  /**
   * What `latest` can do, from its published manifest.
   */
  capabilities: Array<Capability>;
  /**
   * Other enabled sources that list the same id, to install from instead.
   */
  alsoIn: Array<string>;
  /**
   * The ratings those other sources give it, where they have one.
   */
  alsoRated: Array<SourceRating>;
  /**
   * The source takes ratings (`capabilities.ratings`). Muon sends one
   * only for an extension installed from it, or rated before.
   */
  acceptsRatings: boolean;
  id: string;
  /**
   * The [`MarketplaceSource`] id it's listed in.
   */
  source: string;
  displayName: string;
  description: string;
  publisher: MarketplacePublisher;
  categories: Array<string>;
  keywords: Array<string>;
  /**
   * `lucide:<name>`, or the cached icon as a `data:` URL.
   */
  icon: string | null;
  downloads: number;
  /**
   * RFC 3339.
   */
  updatedAt: string;
  /**
   * The newest version this Muon can run, else the newest version.
   */
  latest: string;
  /**
   * Whether any version can run on this Muon.
   */
  compatible: boolean;
  /**
   * The installed version, if any.
   */
  installed: string | null;
  /**
   * The source lists it under `featured`.
   */
  featured: boolean;
  /**
   * `latest`'s permission ids.
   */
  permissions: Array<string>;
  /**
   * `latest`'s contribution counts, e.g. `{"themes": 1}`.
   */
  contributes: { [key in string]: number };
  /**
   * `latest`'s skills, when the source lists them (marketplace protocol
   * §3.3 `skills`).
   */
  skills?: Array<SkillContribution>;
  /**
   * The source's star rating; `None` when it has none or doesn't rate.
   */
  rating: MarketplaceRating | null;
};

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
 * What a hook decided. Which ones count depends on the event: `allow`,
 * `deny` and `ask` for `PreToolUse`; `allow` and `deny` for
 * `PermissionRequest`; `block` for `UserPromptSubmit`, `PostToolUse`,
 * `Stop` and `SubagentStop`. The first `deny` or `block` wins.
 */
export type HookDecision = "allow" | "deny" | "ask" | "block";

/**
 * What a hook receives: JSON on stdin for command hooks, the handler's
 * argument for code hooks.
 */
export type HookInput = {
  /**
   * The thread (Claude Code's name for it).
   */
  session_id: string;
  /**
   * The agent the event is about: the thread or one of its subagents.
   */
  agent_id: string;
  project_id: string;
  /**
   * The agent's worktree.
   */
  cwd: string;
} & (
  | { hook_event_name: "SessionStart"; source: SessionSource }
  | { hook_event_name: "UserPromptSubmit"; prompt: string; attachments: Array<Attachment> }
  | { hook_event_name: "PreToolUse"; tool_name: string; tool_input: JsonValue }
  | {
      hook_event_name: "PermissionRequest";
      tool_name: string;
      tool_input: JsonValue;
      /**
       * What the prompt would say.
       */
      title: string;
      detail: string | null;
    }
  | {
      hook_event_name: "PostToolUse";
      tool_name: string;
      tool_input: JsonValue;
      tool_response: HookToolResponse;
    }
  | {
      hook_event_name: "Stop";
      /**
       * A stop hook already kept this turn going; don't loop forever.
       */
      stop_hook_active: boolean;
      last_reply: string;
    }
  | { hook_event_name: "SubagentStop"; stop_hook_active: boolean; last_reply: string }
  | { hook_event_name: "Notification"; kind: NotificationKind; message: string }
);

export type HookEventInput =
  | { hook_event_name: "SessionStart"; source: SessionSource }
  | { hook_event_name: "UserPromptSubmit"; prompt: string; attachments: Array<Attachment> }
  | { hook_event_name: "PreToolUse"; tool_name: string; tool_input: JsonValue }
  | {
      hook_event_name: "PermissionRequest";
      tool_name: string;
      tool_input: JsonValue;
      /**
       * What the prompt would say.
       */
      title: string;
      detail: string | null;
    }
  | {
      hook_event_name: "PostToolUse";
      tool_name: string;
      tool_input: JsonValue;
      tool_response: HookToolResponse;
    }
  | {
      hook_event_name: "Stop";
      /**
       * A stop hook already kept this turn going; don't loop forever.
       */
      stop_hook_active: boolean;
      last_reply: string;
    }
  | { hook_event_name: "SubagentStop"; stop_hook_active: boolean; last_reply: string }
  | { hook_event_name: "Notification"; kind: NotificationKind; message: string };

export type SessionSource = "startup" | "resume";

export type NotificationKind = "waiting" | "finished" | "problem";

export type HookToolResponse = {
  is_error: boolean;
  /**
   * The one-line summary the transcript shows.
   */
  summary: string;
  /**
   * What the model sees.
   */
  output: string;
};

/**
 * What a hook returns. Every field is optional; `{}` means proceed.
 */
export type HookOutput = {
  decision?: HookDecision | null;
  /**
   * Why; shown to the user and, for `block` and `deny`, to the agent.
   */
  reason?: string | null;
  /**
   * Added for the agent (`SessionStart`, `UserPromptSubmit`, `PostToolUse`).
   */
  additionalContext?: string | null;
  /**
   * `PreToolUse`: the tool input to use instead. Rewrites chain.
   */
  updatedInput?: JsonValue | null;
  /**
   * `UserPromptSubmit`: the message to send instead.
   */
  updatedPrompt?: string | null;
};

/**
 * A command hook from a manifest's `contributes.hooks`.
 */
export type HookContribution = {
  event: HookEvent;
  /**
   * A regex over tool names (`bash`, `edit_file|write_file`, `mcp__.*`).
   * `None` matches everything.
   */
  matcher: string | null;
  command: string;
  timeoutSeconds: number;
};

/**
 * A code hook a `main` page registered with `muon.hooks.on`.
 */
export type CodeHookRegistration = {
  /**
   * Assigned by the frame bridge; comes back in `ExtensionHookCall`.
   */
  id: string;
  event: HookEvent;
  matcher: string | null;
};

/**
 * A project file that defines hooks (`.muon/hooks.json`,
 * `.claude/settings.json`, `.claude/settings.local.json`). Its hooks run
 * only once the user approves them as written.
 */
export type ProjectHookFileStatus = {
  /**
   * Relative to the project.
   */
  file: string;
  /**
   * With matchers mapped to Muon's tool names.
   */
  hooks: Array<HookContribution>;
  state: ProjectHooksState;
};

export type ProjectHooksState = "needsApproval" | "approved" | "denied";

/**
 * A shell command an agent (or a widget button) ran, or a terminal the user
 * opened, tracked from start to exit.
 */
export type ProcessInfo = {
  id: string;
  /**
   * The agent that ran it, and its thread.
   */
  agentId: string;
  threadId: string;
  /**
   * The `bash` call that started it; `None` for a widget's run button.
   */
  callId: string | null;
  command: string;
  cwd: string;
  /**
   * Started in the background: it outlives the call that started it.
   * Background processes run on a terminal, which takes keyboard input.
   */
  background: boolean;
  /**
   * A terminal the user opened: their own shell, which agents can't see
   * unless it's `shared`.
   */
  terminal?: boolean;
  /**
   * A terminal the user shared with the thread's agents: they can read
   * it, and type into it with the user's approval for each line.
   */
  shared?: boolean;
  /**
   * Who opened this terminal, on a shared host: their member id; `None`
   * for the host's own user. Nobody else in the project hears of it
   * (docs/multiplayer/protocol.md §4.4).
   */
  openedBy?: string;
  /**
   * What runs in a terminal's shell right now, by program name (`vim`,
   * `npm`); `None` while it waits at its prompt.
   */
  foreground?: string;
  /**
   * The shell's pid, which is also its process group.
   */
  pid: number | null;
  startedAt: number;
  endedAt: number | null;
  status: ProcessStatus;
  /**
   * Local ports it announced, e.g. 5173 from `http://localhost:5173/`.
   */
  ports: Array<number>;
};

export type ProcessStatus =
  | { state: "running" }
  | { state: "exited"; code: number }
  | { state: "killed" }
  | { state: "timedOut" };

/**
 * What a process printed (stdout and stderr together), for opening its view.
 * Long output keeps its start and its latest part.
 */
export type ProcessLog = {
  head: string;
  /**
   * Empty unless bytes were omitted between `head` and `tail`.
   */
  tail: string;
  omitted: number;
  /**
   * Byte offset just past the last byte included; live `ProcessOutput`
   * continues from here.
   */
  end: number;
};

/**
 * Someone in a thread besides the user: the thread's agent (implicit), an
 * external agent, or (later) another Muon user.
 */
export type Participant = {
  id: string;
  kind: ParticipantKind;
  name: string;
  /**
   * `lucide:<name>` or a small `data:` URL.
   */
  icon: string | null;
  /**
   * `#rgb` or `#rrggbb`, as the agent declares; the UI picks one when absent.
   */
  color?: string;
  /**
   * Where its messages come from, e.g. the agent's host.
   */
  source: string;
  extensionId: string | null;
};

export type ParticipantKind = "agent" | "external" | "user";

/**
 * What an external agent is sent when mentioned.
 */
export type ShareMode = "full" | "sinceLastMention";

export type ExternalReplyStatus = "done" | "inputRequired" | "failed" | "cancelled" | "interrupted";

export type ExternalAuthStatus = "none" | "ready" | "missing";

/**
 * An external agent the user can mention, for the composer and Settings.
 */
export type ExternalAgentSummary = {
  id: string;
  name: string;
  icon: string | null;
  /**
   * `#rgb` or `#rrggbb`, as declared.
   */
  color: string | null;
  description: string;
  /**
   * The host conversations are sent to.
   */
  source: string;
  url: string;
  share: ShareMode;
  extensionId: string | null;
  auth: ExternalAuthStatus;
  /**
   * Its auth is a secret saved in Settings (none given inline).
   */
  takesToken: boolean;
  /**
   * What that secret is, e.g. "API key (X-Api-Key header)".
   */
  credential: string | null;
  /**
   * May it be sent files, in the project asked about.
   */
  files: ExternalFilePolicy;
  /**
   * May the thread's agent ask it on its own, in the project asked about.
   */
  agentInitiated: AgentContactPolicy;
  /**
   * Off when listed in `externalAgents.disabled`: it can't be mentioned.
   */
  enabled: boolean;
  /**
   * The `~/.muon/agents` file that declares it; `None` for an extension's.
   */
  file: string | null;
  /**
   * Its Agent Card as last read; `None` until Muon has read it.
   */
  card: AgentCardInfo | null;
};

/**
 * What an agent's card says, as Muon read it and what it makes of it.
 */
export type AgentCardInfo = {
  cardUrl: string;
  name: string;
  description: string;
  version: string;
  provider: AgentProviderInfo | null;
  documentationUrl: string | null;
  iconUrl: string | null;
  /**
   * The interface Muon talks to; `None` when it offers none Muon speaks.
   */
  endpoint: AgentInterfaceInfo | null;
  /**
   * Every interface it declares, preferred first.
   */
  interfaces: Array<AgentInterfaceInfo>;
  streaming: boolean;
  pushNotifications: boolean;
  extendedCard: ExtendedCardState;
  /**
   * A2A extensions it declares, by URI, and whether it requires them.
   */
  extensions: Array<AgentExtensionInfo>;
  /**
   * What it takes and returns (media types), its skills' own included.
   */
  inputModes: Array<string>;
  outputModes: Array<string>;
  skills: Array<AgentSkillInfo>;
  auth: CardAuth;
  signature: CardSignature;
  /**
   * Where it falls short of the spec, by field.
   */
  problems: Array<CardProblem>;
  /**
   * What Muon makes of it: unsupported transports, auth it can't do, …
   */
  notes: Array<string>;
  /**
   * When it was read (ms since the epoch).
   */
  fetchedAt: number;
  /**
   * Why this is an older copy: the last read failed (e.g. offline).
   */
  stale: string | null;
  /**
   * The endpoint the card now names, when it moved off the origin the
   * user agreed to; Muon sends nothing there until the user accepts it.
   */
  movedEndpoint: string | null;
};

export type AgentProviderInfo = { organization: string; url: string | null };

export type AgentInterfaceInfo = {
  url: string;
  binding: string;
  protocolVersion: string;
  tenant: string | null;
};

export type AgentExtensionInfo = { uri: string; required: boolean };

export type AgentSkillInfo = {
  id: string;
  name: string;
  description: string;
  tags: Array<string>;
  examples: Array<string>;
  inputModes: Array<string>;
  outputModes: Array<string>;
};

/**
 * The credential a card asks for.
 */
export type CardAuth = {
  /**
   * "an API key in the X-Api-Key header"; `None` when it needs none.
   */
  needs: string | null;
  /**
   * Muon can send it.
   */
  supported: boolean;
};

export type ExtendedCardState = "none" | "needsCredentials" | "fetched" | "failed";

export type SignatureState = "unsigned" | "verified" | "unverified" | "invalid";

export type CardSignature = {
  state: SignatureState;
  /**
   * Which key, or what's missing.
   */
  detail: string | null;
};

/**
 * A card field that breaks the spec. Fatal ones keep Muon from using it.
 */
export type CardProblem = {
  /**
   * e.g. `skills[2].tags`; empty for the card as a whole.
   */
  path: string;
  message: string;
  fatal: boolean;
};

/**
 * An agent found from a URL, before it's added (`discover_external_agent`).
 */
export type DiscoveredAgent = {
  /**
   * An id for `~/.muon/agents/<id>.json`, free to use.
   */
  suggestedId: string;
  card: AgentCardInfo;
  /**
   * The agent already added with this card, if any.
   */
  existing: string | null;
};

/**
 * Whether an external agent may be sent files from a thread.
 */
export type FileAccess = "ask" | "allowReads" | "never";

/**
 * An agent's file access in one project: what its declaration says, the
 * user's own rule (which wins), and the result.
 */
export type ExternalFilePolicy = {
  access: FileAccess;
  /**
   * The globs sent without asking.
   */
  globs: Array<string>;
  declaredAccess: FileAccess;
  declaredGlobs: Array<string>;
  /**
   * Set by the user for this project; `None` follows the declaration.
   */
  userAccess: FileAccess | null;
  /**
   * "Always allow" globs the user saved for this project.
   */
  userGlobs: Array<string>;
};

export type FileShareRequest = {
  id: string;
  participantId: string;
  /**
   * What it asks about, in order.
   */
  files: Array<FileShareEntry>;
  /**
   * Requested paths that won't be sent whatever the answer, and why.
   */
  skipped: Array<SkippedFile>;
  by: FileRequester;
  /**
   * The agent's reason, when it asked.
   */
  reason: string | null;
  /**
   * The glob "Always allow" offers; `None` when only secrets are asked about.
   */
  suggestedGlob: string | null;
};

export type FileShareEntry = {
  /**
   * Worktree-relative, or an `artifact:` path.
   */
  path: string;
  bytes: number;
  /**
   * Looks like a secret or key file: sent only with `allowWithSecrets`.
   */
  secret: boolean;
};

export type FileRequester = "user" | "agent" | "threadAgent";

export type FileShareDecision = "allowOnce" | "allowAlways" | "allowWithSecrets" | "deny";

export type SharedFile = { path: string; bytes: number };

export type SkippedFile = {
  /**
   * A path, or a pattern that matched nothing.
   */
  path: string;
  /**
   * Short and plain, e.g. "over 2 MB", "you declined".
   */
  reason: string;
};

/**
 * A file an external agent sent, saved with the thread's artifacts.
 */
export type ReceivedFile = {
  /**
   * `artifact:external/<agent>/<name>`.
   */
  path: string;
  bytes: number;
};

/**
 * Whether the thread's agent may ask an external agent on its own, with
 * `ask_external_agent`. Separate from the user's @mentions.
 */
export type AgentContact = "ask" | "allow" | "never";

/**
 * An agent's `agentInitiated` setting in one project: its declaration, the
 * user's choice (which wins), and the result.
 */
export type AgentContactPolicy = {
  contact: AgentContact;
  declared: AgentContact;
  user: AgentContact | null;
};

/**
 * Who started an exchange with an external agent, when it wasn't the user.
 */
export type Initiator = "agent";

/**
 * What an agent asked an external agent.
 */
export type AgentQuestion = {
  /**
   * The thread, or the subagent that asked.
   */
  agentId: string;
  text: string;
  /**
   * False when only this message was sent, without the conversation.
   */
  sharesThread: boolean;
};

/**
 * The card shown before an agent asks an external agent.
 */
export type ExternalAskRequest = {
  participantId: string;
  name: string;
  icon: string | null;
  source: string;
  /**
   * Which agent asks: the thread's, or a subagent (by its title).
   */
  askedBy: string;
  askedByName: string | null;
  message: string;
  sharesThread: boolean;
  files: Array<string>;
  /**
   * Not in the thread yet: allowing also shares the thread with it.
   */
  joins: boolean;
};

/**
 * A thread that waits for its trigger before it runs its prompt.
 */
export type Schedule = {
  /**
   * What the thread is asked to do once it starts.
   */
  prompt: string;
  /**
   * It starts once every condition holds.
   */
  trigger: Array<ScheduleCondition>;
  state: ScheduleState;
  /**
   * Why it waits for the user, while `state` is `blocked`.
   */
  blockedReason?: string;
  /**
   * What its worktree is planned to start from; decided again when it fires.
   */
  base: ScheduleBase;
  /**
   * The thread whose agent scheduled it; `None` when the user did.
   */
  scheduledBy?: string;
  /**
   * Whose account runs it, in a shared project: whoever created,
   * confirmed or last changed it (docs/multiplayer/protocol.md §9.9).
   */
  payer?: string;
  /**
   * The recurring schedule that started this thread as one of its runs.
   */
  recurring?: RecurringOrigin;
};

/**
 * Which recurring schedule a thread is a run of, as it was named then.
 */
export type RecurringOrigin = { scheduleId: string; title: string };

export type ScheduleCondition =
  { type: "afterThreads"; threadIds: Array<string>; when: WaitFor } | { type: "at"; time: number };

export type WaitFor = "allDone" | "anyDone";

export type ScheduleState = "waiting" | "blocked" | "fired";

/**
 * What a scheduled thread's worktree starts from.
 */
export type ScheduleBase = {
  /**
   * The one dependency whose unmerged branch it builds on; `None`: the
   * project's checkout as it is when it fires.
   */
  threadId: string | null;
  /**
   * That branch, or the project's current branch; `None` outside git.
   */
  branch: string | null;
};

/**
 * An agent's `schedule_thread` call, waiting for the user to confirm.
 */
export type ScheduleProposal = {
  id: string;
  title: string;
  prompt: string;
  trigger: Array<ScheduleCondition>;
  base: ScheduleBase;
  /**
   * Work that repeats: confirming creates a recurring schedule, and
   * `trigger` is empty.
   */
  recurring?: RecurringPlan;
};

/**
 * How an agent's proposed recurring schedule repeats.
 */
export type RecurringPlan = {
  recurrence: Recurrence;
  timeZone: string;
  base?: string;
  fetchFirst: boolean;
  /**
   * Its first run, if confirmed now.
   */
  nextRun?: number;
};

/**
 * A new scheduled thread, from the composer.
 */
export type ScheduleRequest = {
  prompt: string;
  trigger: Array<ScheduleCondition>;
  title?: string | null;
  options: AgentOptions;
};

/**
 * Changes to a schedule or a proposal; absent fields stay as they are.
 */
export type ScheduleEdit = {
  title?: string | null;
  prompt?: string | null;
  trigger?: Array<ScheduleCondition> | null;
};

/**
 * A message for the user once its trigger is met, set by a thread's agent.
 * The scheduler notifies the user and starts nothing (docs/scheduled-threads.md §8).
 */
export type Reminder = {
  id: string;
  message: string;
  /**
   * It fires once every condition holds, by the same rules as a scheduled thread.
   */
  trigger: Array<ScheduleCondition>;
  /**
   * `waiting` or `blocked`; one that fired is gone.
   */
  state: ScheduleState;
  /**
   * Why it waits for the user, while `state` is `blocked`.
   */
  blockedReason?: string;
  /**
   * Whose turn set it, in a shared project: the one person it notifies
   * (docs/multiplayer/protocol.md §9.9). `None` outside shared projects.
   */
  setBy?: string;
};

/**
 * A template that starts a new thread in its project each time it comes
 * round: "every Monday at 9:00, update the dependencies".
 */
export type RecurringSchedule = {
  id: string;
  projectId: string;
  title: string;
  prompt: string;
  recurrence: Recurrence;
  /**
   * The IANA time zone its times are read in, e.g. `Europe/Berlin`:
   * its author's, wherever it fires.
   */
  timeZone: string;
  /**
   * The branch or ref each run's worktree starts from, e.g. `origin/main`;
   * `None` for the project's main branch as it is then.
   */
  base?: string;
  /**
   * Run `git fetch` before each run, which updates only remote-tracking branches.
   */
  fetchFirst: boolean;
  options: AgentOptions;
  /**
   * The sidebar folder its runs go in; `None` for the top level.
   */
  folderId?: string;
  enabled: boolean;
  /**
   * Whose account runs it, in a shared project: whoever created or last
   * changed it (docs/multiplayer/protocol.md §9.9).
   */
  payer?: string;
  lastRun?: RecurringRun;
  /**
   * When it runs next; `None` while it's off.
   */
  nextRun?: number;
  /**
   * The runner it lives and fires on; `None` for this machine. Set by
   * the desktop's hub, never by an engine.
   */
  runner?: string;
  createdAt: number;
};

/**
 * When a recurring schedule comes round. Times of day are in its time zone.
 */
export type Recurrence =
  | { type: "daily"; at: TimeOfDay }
  | { type: "weekly"; days: Array<number>; at: TimeOfDay }
  | { type: "everyHours"; hours: number; from: number }
  | { type: "monthly"; day: number; at: TimeOfDay }
  | { type: "cron"; expression: string };

export type TimeOfDay = { hour: number; minute: number };

/**
 * How a recurring schedule's last run went.
 */
export type RecurringRun =
  | { type: "started"; due: number; threadId: string }
  | { type: "missed"; due: number }
  | { type: "failed"; due: number; error: string };

/**
 * A new recurring schedule, or the whole of an edited one.
 */
export type RecurringRequest = {
  title: string;
  prompt: string;
  recurrence: Recurrence;
  /**
   * `None` for the engine's own time zone.
   */
  timeZone?: string | null;
  base?: string | null;
  fetchFirst: boolean;
  options: AgentOptions;
  folderId?: string | null;
};

/**
 * What the running engine was built from (`engine_info`). The UI compares `protocol` with the
 * fingerprint it was served with to notice an engine older than itself.
 */
export type EngineInfo = {
  /**
   * The protocol fingerprint (`muon_core::build_info::PROTOCOL`).
   */
  protocol: string;
  /**
   * The package version, plus `+<short commit>` from a git checkout.
   */
  version: string;
  /**
   * `restart_app` can bring up a rebuilt engine: only under `pnpm dev:steady`'s launcher.
   */
  canRestart: boolean;
};

/**
 * A dock arrangement, independent of dockview (docs/schemas/layout-spec.schema.json). Threads
 * always sit in the left sidebar; the UI skips panel kinds it doesn't know.
 */
export type LayoutSpec = {
  /**
   * Views in the sidebar after Threads, which is always there and first.
   */
  sidebar: Array<PanelRef>;
  /**
   * Everything right of the sidebar.
   */
  main: LayoutNode;
};

/**
 * A split of the space, or one dock group.
 */
export type LayoutNode = LayoutSplit | LayoutGroup;

export type LayoutSplit = {
  /**
   * `row`: children side by side, left to right. `column`: stacked, top to bottom.
   */
  split: SplitDirection;
  children: Array<LayoutNode>;
  /**
   * The fraction of its parent's space, between 0 and 1. Unsized siblings share the rest.
   */
  size?: number;
};

export type SplitDirection = "row" | "column";

/**
 * One dock group: its panels as tabs, the first in front.
 */
export type LayoutGroup = { panels: Array<PanelRef>; size?: number };

/**
 * A panel in a layout: a panel kind, or a small object for kinds that take a parameter.
 */
export type PanelRef = string | { browser: string } | { thread: string } | { extension: string };

/**
 * What a contributed layout profile looks like, for the UI.
 */
export type LayoutProfileContribution = {
  /**
   * `<extensionId>/<profileId>`.
   */
  id: string;
  extensionId: string;
  title: string;
  /**
   * One line on what it changes, e.g. "Browser beside the thread, Changes behind it".
   */
  description: string;
  spec: LayoutSpec;
  /**
   * Files that mark a project the profile suits; any one of them is enough.
   */
  detectFiles: Array<string>;
};

/**
 * A layout an agent suggested, a contributed profile or its own spec; or
 * one a person shared, always as a spec.
 */
export type LayoutSuggestion = {
  /**
   * Unique: the id of the tool call that made it, or of the share.
   */
  id: string;
  /**
   * A [`LayoutProfileContribution`] id, when it named one.
   */
  profile: string | null;
  /**
   * Its own arrangement, when it named no profile.
   */
  spec: LayoutSpec | null;
  /**
   * The profile's title, or the name given to the spec.
   */
  title: string;
  /**
   * Why, in one short sentence; empty for a person's.
   */
  reason: string;
};

/**
 * What a person may do in one shared project (docs/multiplayer/protocol.md
 * §4.1). Ordered: each role includes everything the ones before it can do.
 */
export type Role = "viewer" | "commenter" | "collaborator" | "approver" | "admin" | "owner";

/**
 * A member as others see them, with their role in the project at hand.
 */
export type MemberInfo = {
  id: string;
  /**
   * What the inviter called them; shown first (§2.2).
   */
  label: string;
  /**
   * What they call themselves.
   */
  name: string;
  /**
   * Index into the UI's person palette, derived by the host from `id`.
   */
  color: number;
  role: Role;
  /**
   * Their picture, by the SHA-256 of its bytes (hex); `readAvatar` fetches
   * it. Absent when they have none.
   */
  avatar?: string;
};

/**
 * A person's note on part of a thread.
 */
export type Comment = { id: string; target: CommentTarget; text: string };

/**
 * What a comment is attached to. Told apart by their fields: `{ path }`,
 * `{ toolCallId }` or `{ turn }`.
 */
export type CommentTarget =
  { path: string; line?: number; turn?: number } | { toolCallId: string } | { turn: number };

/**
 * Why a turn in `members` mode paused (§9.7).
 */
export type PauseReason = "loopGone" | "budget" | "left";

/**
 * Why a host offers a device a turn (§9.4).
 */
export type TurnOfferReason = "message" | "schedule" | "queued";

/**
 * One project item a shared host recorded, in the host's order.
 */
export type ProjectEnvelope = {
  /**
   * Monotonic across the host's project items.
   */
  seq: number;
  projectId: string;
  at: number;
  /**
   * Who did it; absent for what the host did on its own.
   */
  by?: string;
  event: ProjectEvent;
};

/**
 * What happened to a shared project as a whole (§12.5).
 */
export type ProjectEvent =
  | { type: "shared"; name: string; policy: ProjectPolicy }
  | { type: "unshared" }
  | {
      type: "memberJoined";
      member: MemberInfo;
      /**
       * The invite they redeemed; absent for the owner.
       */
      invite?: string;
    }
  | { type: "memberLeft"; member: string }
  | { type: "memberRemoved"; member: string }
  | { type: "roleChanged"; member: string; role: Role }
  | { type: "deviceAdded"; member: string; device: string }
  | { type: "deviceRevoked"; member: string; device: string }
  | { type: "inviteCreated"; invite: InviteSummary }
  | { type: "inviteRevoked"; invite: string }
  | { type: "policyChanged"; policy: ProjectPolicy }
  | { type: "hostRenamed"; name: string }
  | { type: "avatarChanged"; member: string; avatar?: string }
  | { type: "foldersChanged"; folders: Array<ThreadFolder> }
  | { type: "recurringSchedulesChanged"; schedules: Array<RecurringSchedule> };

/**
 * An invite's terms, as admins see them (§2.3). Never its secret.
 */
export type InviteSummary = {
  id: string;
  role: Role;
  label: string;
  expires: number;
  /**
   * How many people may redeem it.
   */
  uses: number;
  admit: AdmitMode;
  /**
   * Set when it adds a device to an existing member (§2.7).
   */
  member?: string;
};

/**
 * How someone who redeemed an invite gets in.
 */
export type AdmitMode = "confirm";

/**
 * A shared project's policy (§4.5): shared state on the host, set by
 * admins and recorded as `policyChanged`. Missing fields take their defaults.
 */
export type ProjectPolicy = {
  /**
   * Where the model is called from, and whose keys pay (§9.1).
   */
  turns: TurnMode;
  /**
   * In `members` mode, what a schedule does when it fires while its payer is offline.
   */
  awayRuns: AwayRuns;
  /**
   * The loosest permission mode a turn with input from someone other
   * than the owner may run in (§8.5).
   */
  floor: PermissionMode;
  /**
   * Whether an approver may answer prompts their own turns raised. The
   * owner's own turns are exempt.
   */
  selfApprove: boolean;
  /**
   * The highest role admins may invite.
   */
  inviteMaxRole: Role;
  budgets: Budgets;
  /**
   * Whether members' clients keep a copy of the project's stream for offline reading.
   */
  keepCopies: boolean;
  /**
   * The lowest role that may fetch a thread's branch to their own machine.
   */
  allowGitFetch: Role;
  /**
   * Who may use terminals: the owner, or admins on sandboxed hosts.
   */
  shell: Role;
  /**
   * Listed for the members of the host, who may ask to join it
   * (`listJoinable`): its name and description, never its contents.
   */
  discoverable: boolean;
  /**
   * One line on what the project is, where it's listed.
   */
  description?: string;
};

/**
 * Where a shared project's turns call the model from (§9.1).
 */
export type TurnMode = "members" | "host";

/**
 * What a `members`-mode schedule does when it fires while its payer is offline (§9.9).
 */
export type AwayRuns = "wait" | "host";

/**
 * Limits on what the host's keys pay for, in US dollars (§9.11).
 */
export type Budgets = {
  /**
   * Each member's daily limit; absent: no limit.
   */
  memberDaily?: number;
  /**
   * The whole project's monthly limit; absent: no limit.
   */
  projectMonthly?: number;
  /**
   * Particular members' own limits, and in `members` mode the people
   * whose turns the host's keys pay for (plan.md §6, question 12; M2).
   */
  members: { [key in string]: MemberBudget };
};

/**
 * One member's budget on the host's keys.
 */
export type MemberBudget = {
  /**
   * Their daily limit, in place of `memberDaily`.
   */
  daily?: number;
  /**
   * In a `members`-mode project, their turns run on the host's keys, as
   * in `host` mode: the owner's "Uses my keys" for someone without a
   * provider (M2).
   */
  usesHostKeys: boolean;
};

/**
 * A way to share, picked in one go in the share dialog
 * (`contributes.sharingPresets`, docs/multiplayer/teams.md). Only values
 * the dialog itself offers are allowed.
 */
export type SharingPreset = {
  /**
   * `<extensionId>/<presetId>`.
   */
  id: string;
  extensionId: string;
  title: string;
  /**
   * One line on who it's for and what they can do.
   */
  description: string;
  /**
   * The invite's role.
   */
  role: Role;
  /**
   * How long the invite lasts, in milliseconds.
   */
  expiresIn: number;
  /**
   * How many people can use the invite.
   */
  uses: number;
  /**
   * For a project shared for the first time: whose keys pay.
   */
  turns?: TurnMode;
  /**
   * For a project shared for the first time: the loosest permission
   * mode with others' input (`ask` or `autoEdit`).
   */
  floor?: PermissionMode;
  /**
   * For a project whose turns use this Mac's keys: each person's daily
   * budget, in US dollars.
   */
  dailyBudget?: number;
};

/**
 * An organization's team profile (`contributes.teams`): its relays, the
 * servers people can join, and its defaults for sharing.
 */
export type TeamInfo = {
  /**
   * `<extensionId>/<teamId>`.
   */
  id: string;
  extensionId: string;
  name: string;
  /**
   * Relay addresses (`wss://…`), added to the ones in `multiplayer.relays`.
   */
  relays: Array<string>;
  servers: Array<TeamServer>;
  /**
   * [`SharingPreset`] ids, shown first in the share dialog.
   */
  presets: Array<string>;
  policy: TeamPolicy;
  /**
   * The company's identity provider, for signing in to the team's
   * servers without invites (docs/multiplayer/sso.md §4.2).
   */
  sso?: TeamSso;
};

/**
 * A team's company sign-in: the provider people sign in with, as the
 * team's servers expect. Nothing in it is secret.
 */
export type TeamSso = {
  /**
   * The provider's issuer URL, as its discovery document says it.
   */
  issuer: string;
  clientId: string;
  /**
   * Scopes beyond `openid email profile`.
   */
  scopes: Array<string>;
  /**
   * Extra parameters for the provider's sign-in page, such as Google's `hd`.
   */
  params: { [key in string]: string };
  /**
   * A fixed port for the browser to come back to, else any free one.
   */
  redirectPort?: number;
};

/**
 * A host an organization runs, such as a build server.
 */
export type TeamServer = {
  name: string;
  /**
   * Its Chamber address, e.g. `wss://muon.acme.dev/chamber`.
   */
  url: string;
  /**
   * Its Ed25519 public key, base64url without padding: the key the
   * connection must present.
   */
  hostKey: string;
};

/**
 * A team's defaults for newly shared projects; what it leaves out comes
 * from the `multiplayer.*` settings.
 */
export type TeamPolicy = { turns?: TurnMode; floor?: PermissionMode; dailyBudget?: number };

/**
 * Defaults for setting up a runner (`contributes.runnerProfiles`,
 * docs/remote-runners.md §15): `muon-runner up --profile <id>` applies one.
 */
export type RunnerProfile = {
  /**
   * `<extensionId>/<profileId>`.
   */
  id: string;
  extensionId: string;
  title: string;
  description: string;
  /**
   * The folder whose git repositories the runner serves, e.g. `~/projects`.
   */
  projects?: string;
  /**
   * Whose keys pay for its shared projects' turns.
   */
  turns: TurnMode;
  /**
   * In `host` mode, each person's daily budget in US dollars.
   */
  dailyBudget?: number;
  /**
   * The runner runs in a container or VM used for nothing else, so
   * admins may use terminals there (protocol §4.1, `shell`).
   */
  sandbox: boolean;
  /**
   * Its projects are listed for the runner's members, who may ask to
   * join them (`discoverable`, protocol §12.6 `listJoinable`).
   */
  listed: boolean;
  /**
   * The providers whose keys the runner should hold, e.g. `anthropic`.
   */
  providers: Array<string>;
  /**
   * Relay addresses the runner registers with, after its own.
   */
  relays: Array<string>;
  /**
   * The [`SharingPreset`] its projects are shared and invited with.
   */
  sharingPreset?: string;
};

/**
 * One device's presence on a shared host (§7). Live only, never recorded.
 */
export type PresenceEntry = {
  member: string;
  device: string;
  /**
   * What they're looking at.
   */
  view?: PresencePlace;
  /**
   * Where their cursor or selection is.
   */
  focus?: PresencePlace;
  /**
   * The thread whose composer they're typing in.
   */
  typing?: string;
  at: number;
};

/**
 * A place in a shared project someone is looking at.
 */
export type PresencePlace = {
  kind: PresenceKind;
  /**
   * The shared project it's in. The host sets it from the thread when
   * there is one, so clients can tell which project people are in.
   */
  project?: string;
  thread?: string;
  /**
   * A file's project-relative path, or a browser page's URL path (no query).
   */
  path?: string;
  /**
   * `[startLine, startColumn, endLine, endColumn]` ranges, 1-based.
   */
  selection?: Array<[number, number, number, number]>;
  /**
   * Where a transcript is scrolled to: the time of the row at the middle
   * of the view (its event's `at`), which every device has alike. In a
   * `focus`, whose `thread` is the agent the transcript is of.
   */
  itemAt?: number;
};

export type PresenceKind = "project" | "thread" | "file" | "diff" | "page";

/**
 * Your profile for shared projects (Settings → Multiplayer): the picture
 * people see beside your name, kept in `~/.muon/profile/`. Your name is the
 * `multiplayer.name` setting.
 */
export type Profile = {
  /**
   * The picture's hash, as hosts are sent it; none without a picture.
   */
  picture?: string;
};

/**
 * What an invite says, for the join sheet (docs/multiplayer/ux.md §4). A
 * link carries the terms, signed by the host; a code carries none of them.
 */
export type InvitePreview = {
  /**
   * A typed code: the host's key couldn't be checked in advance, and the
   * person also gives the address.
   */
  byCode: boolean;
  /**
   * The terms below are absent for a code.
   */
  projectName?: string;
  hostName?: string;
  /**
   * The host key's fingerprint, eight groups of four (protocol §2.1).
   */
  fingerprint?: string;
  role?: Role;
  /**
   * The inviter's name.
   */
  inviter?: string;
  expires?: number;
  /**
   * Why it can't be used, when it can't.
   */
  problem?: InviteProblem;
};

export type InviteProblem = "invalid" | "expired";

/**
 * A redeemed invite, waiting to be let in (protocol §2.5).
 */
export type JoinStatus = {
  /**
   * The shared host's runner on this desktop, once admitted.
   */
  runner: string;
  /**
   * The six-digit verification code to read to the inviter, as `482 913`.
   */
  code: string;
  /**
   * When the waiting room gives up.
   */
  expires: number;
};

/**
 * What a team server lists for this device (protocol §12.6 `listJoinable`).
 */
export type TeamDirectory = {
  /**
   * Whether this device is a member of the host. Until it is, the host
   * lists nothing; it can ask to be let in, or redeem a team invite.
   */
  member: boolean;
  /**
   * Whether it already asked and waits to be let in.
   */
  waiting: boolean;
  /**
   * The projects listed for the team that this device isn't in.
   */
  projects: Array<JoinableProject>;
};

/**
 * A project a host lists for its members to ask to join: what it is, and nothing of what's in it.
 */
export type JoinableProject = {
  id: string;
  name: string;
  description?: string;
  /**
   * The role a company sign-in rule gives here: opening it joins at
   * once (docs/multiplayer/sso.md §5). Absent means asking an admin.
   */
  role?: Role;
};

/**
 * Who can reach this Mac when it shares a project, as the share dialog's
 * first-share check found it (docs/multiplayer/ux.md §3).
 */
export type Reachability = {
  /**
   * This Mac's address on Tailscale, when it's on a tailnet.
   */
  tailscale?: string;
  /**
   * Each relay this Mac would register with, and whether it took a registration.
   */
  relays: Array<RelayCheck>;
  /**
   * Whether people on the same network can connect directly: this Mac
   * has a local network address and `multiplayer.lan` is on, or
   * `multiplayer.listen` is open beyond this Mac.
   */
  localNetwork: boolean;
};

/**
 * One relay, tried with a registration.
 */
export type RelayCheck = {
  /**
   * `wss://relay.example.org`
   */
  url: string;
  reachable: boolean;
};

/**
 * A new invite (protocol §12.6 `createInvite`).
 */
export type CreatedInvite = {
  /**
   * `muon://join#c1.…`
   */
  link: string;
  /**
   * `7KQ4-XM2P-9DRT-Q3VB`, for reading out with the address.
   */
  code: string;
  invite: InviteSummary;
};

/**
 * One person in a shared project, for the members panel.
 */
export type MemberEntry = {
  /**
   * Has a device connected now.
   */
  online: boolean;
  /**
   * Their devices; listed for admins only.
   */
  devices?: Array<string>;
  id: string;
  /**
   * What the inviter called them; shown first (§2.2).
   */
  label: string;
  /**
   * What they call themselves.
   */
  name: string;
  /**
   * Index into the UI's person palette, derived by the host from `id`.
   */
  color: number;
  role: Role;
  /**
   * Their picture, by the SHA-256 of its bytes (hex); `readAvatar` fetches
   * it. Absent when they have none.
   */
  avatar?: string;
};

/**
 * Which group a branch is listed in.
 */
export type GitBranchKind = "local" | "remote" | "thread";

/**
 * One commit, as the Git panel lists it.
 */
export type GitCommit = {
  sha: string;
  subject: string;
  author: string;
  /**
   * When it was committed.
   */
  at: number;
};

export type GitBranch = {
  /**
   * `main`, `origin/main`, `muon/fix-login-ab12`.
   */
  name: string;
  kind: GitBranchKind;
  /**
   * Its newest commit.
   */
  head: GitCommit;
  /**
   * Commits it has that the default branch doesn't. Absent for the
   * default branch itself, without a default branch, or on a git too old
   * to count them for many branches at once.
   */
  ahead?: number;
  /**
   * Commits the default branch has that it doesn't; absent as `ahead` is.
   */
  behind?: number;
  /**
   * Local and thread branches: the remote branch it tracks, `origin/feature/x`.
   */
  upstream?: string;
  /**
   * Thread branches: the thread working on it, while Muon knows it.
   */
  threadId?: string;
};

/**
 * The user's own checkout of a project. Muon only reads it.
 */
export type GitCheckout = {
  /**
   * Absent on a detached HEAD.
   */
  branch?: string;
  /**
   * Files with uncommitted changes, untracked ones included.
   */
  changed: number;
};

/**
 * A project's branches (`git_branches`).
 */
export type GitBranches = {
  /**
   * What branches are compared against: `main`, or `origin/main` when
   * there's no local one. Absent when the project has neither.
   */
  defaultBranch?: string;
  checkout: GitCheckout;
  branches: Array<GitBranch>;
};

/**
 * A thread's own branch against the branch its work merges into: what's
 * unmerged, what it's missing, and whether merging would conflict. Counts
 * only, never a diff.
 */
export type MergeState = {
  /**
   * The branch the project's checkout is on, which a merge goes into: `main`.
   */
  target: string;
  /**
   * The thread branch's newest commit.
   */
  head: string;
  /**
   * Commits on the thread's branch that `target` doesn't have.
   */
  ahead: number;
  /**
   * Commits on `target` that the thread's branch doesn't have. Always 0
   * for a thread in Done, where nothing is brought in.
   */
  behind: number;
  /**
   * The thread's worktree has changes that aren't committed.
   */
  uncommitted: boolean;
  /**
   * Files merging into `target` would conflict in. Absent when git is
   * too old to tell without merging (before 2.38).
   */
  conflicts?: number;
};

/**
 * What Merge or Update did (`mergeThread`, `updateThread`).
 */
export type MergeOutcome = { kind: "done"; head: string } | { kind: "asked" };

/**
 * How a merge request ended (`MergeRequestEnded`).
 */
export type MergeRequestEnd =
  | { kind: "merged"; head: string }
  | { kind: "left"; notReady?: string; error?: string }
  | { kind: "dropped"; reason: MergeDropped };

/**
 * Why a pending merge was dropped.
 */
export type MergeDropped = "cancelled" | "newMessage" | "stopped";

/**
 * One page of a branch's history, newest first (`git_log`).
 */
export type GitLog = {
  commits: Array<GitCommit>;
  /**
   * Older commits follow; ask again with `skip` past these.
   */
  more: boolean;
};

/**
 * What one commit changed (`git_commit_files`).
 */
export type GitCommitFiles = {
  commit: GitCommit;
  /**
   * Its first parent, which the files are compared with; absent for a
   * first commit, whose files are all new.
   */
  parent?: string;
  files: Array<ChangedFile>;
};

/**
 * One branch against another, as a pull request would show it (`git_compare`).
 */
export type GitComparison = {
  /**
   * The commits compared, resolved.
   */
  base: string;
  head: string;
  /**
   * Where `head` left `base`; the files are what `head` changed since.
   * Absent for unrelated histories, which compare the two tips.
   */
  mergeBase?: string;
  /**
   * Commits `head` has that `base` doesn't, and the reverse.
   */
  ahead: number;
  behind: number;
  files: Array<ChangedFile>;
};

/**
 * A named branch from a thread's work, for sharing or a pull request
 * (`create_branch`). It's never checked out.
 */
export type CreateBranch = {
  name: string;
  /**
   * Push it to `origin`, without making a local branch.
   */
  push: boolean;
  /**
   * Also make a local branch at the thread's commit.
   */
  local: boolean;
  /**
   * The user confirmed moving a branch of this name that this thread made before.
   */
  moveExisting: boolean;
};

export type CreateBranchOutcome =
  | {
      kind: "created";
      name: string;
      /**
       * The thread's commit it points at.
       */
      sha: string;
      /**
       * The remote it was pushed to, `origin`.
       */
      pushedTo?: string;
      /**
       * A local branch was made (or moved).
       */
      local: boolean;
    }
  | {
      kind: "exists";
      local: boolean;
      remote: boolean;
      /**
       * Every one that exists was made from this thread, so it may be moved
       * once the user confirms (`move_existing`). Otherwise pick another name.
       */
      movable: boolean;
    };
