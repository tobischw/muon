// Folds the engine's event stream into per-agent state. Pure: no I/O, no clock.
import {
  ACTIVE_STATUSES,
  type AgentId,
  type AgentQuestion,
  type AgentInfo,
  type AgentStatus,
  type Attachment,
  type AgentEvent,
  type Envelope,
  type Outcome,
  type PermissionDecision,
  type PermissionRequest,
  type ProjectId,
  type QuestionAnswer,
  type QuestionRequest,
  type ToolCall,
  type ToolResult,
  type Usage,
  type ContextUsage,
  type JsonValue,
  type MessageMode,
  type ProcessId,
  type ProcessInfo,
  type Widget,
  type ExternalReplyStatus,
  type FileShareDecision,
  type FileShareRequest,
  type Participant,
  type ReceivedFile,
  type ProblemReport,
  type Reminder,
  type Schedule,
  type Snapshot,
  type ScheduleProposal,
  type McpServerProposal,
  type LayoutSuggestion,
  type SharedFile,
  type SkippedFile,
  type MemberId,
  type MergeRequestEnd,
  type MergeState,
  type PauseReason,
  type ProjectEnvelope,
} from "@/lib/protocol";
import { normalizeProcess } from "@/lib/normalize";
import { trackTasks, type TrackedTask } from "./tasks";
import { dropStreamed, withRetryNotice } from "./retries";
import { type Citation, withCitation } from "./citations";
import { applyProjectEvents, NO_SHARED_PROJECTS, type SharedProjects } from "./shared-projects";

type ItemBody =
  /**
   * `by`: who wrote it, in a shared project; absent for the host's own user. `skills`: the skills
   * it started with `/name`.
   */
  | { kind: "user"; turn: number; text: string; attachments: Attachment[]; by?: MemberId; skills?: string[] }
  /** A user message that went only to external participants (`to`), not to the agent. */
  | { kind: "mention"; text: string; to: string[]; attachments: Attachment[] }
  /** An external participant's reply; `replying` while it streams (the live text is in the external live store). */
  | {
      kind: "external";
      messageId: string;
      participantId: string;
      text: string;
      status: ExternalReplyStatus | "replying";
      error: string | null;
      /** Files sent to it with the message or its file requests, and those held back. */
      sent: SharedFile[];
      skipped: SkippedFile[];
      /** Files it sent, saved as thread artifacts. */
      received: ReceivedFile[];
      /** Times Muon asked before sending it files, in order. */
      fileRequests: ExternalFileRequest[];
      /** Set when an agent asked it with `ask_external_agent`, not the user: who asked, and what. */
      question?: AgentQuestion;
    }
  /** `citations`: the pages the provider says parts of the text draw on. */
  | { kind: "text"; text: string; citations?: Citation[] }
  | { kind: "thinking"; text: string }
  /** `finishedAt` is when the result arrived; null while running. */
  | { kind: "tool"; call: ToolCall; result: ToolResult | null; finishedAt: number | null }
  | { kind: "permission"; request: PermissionRequest; decision: PermissionDecision | null }
  /** `answers` is null while pending and when skipped. */
  | { kind: "question"; request: QuestionRequest; answers: QuestionAnswer[] | null; state: QuestionState }
  /**
   * A widget the agent showed; updated in place when it re-sends the same id. `submitted` holds the
   * values the user sent; `runs` the result of each button `run` command, by command.
   */
  | { kind: "widget"; widget: Widget; submitted: Record<string, JsonValue> | null; runs: Record<string, WidgetRun> }
  | { kind: "checkpoint"; turn: number; sha: string }
  /** A conversation about this worktree file started here; its tab shows the file's changes. */
  | { kind: "focus"; path: string }
  /** The user discarded this file's changes. */
  | { kind: "discarded"; path: string }
  /** `approvals`: about project MCP servers or hooks waiting for approval; links to where they're approved. */
  /** `retryAt`: a retried model call's notice, tried again then; `offline` while waiting for the network. */
  /** `interrupted`: the turn was cut off when Muon closed; Resume goes here. */
  | { kind: "notice"; message: string; approvals?: boolean; retryAt?: number; offline?: boolean; interrupted?: boolean }
  /** An extension or project hook changed something: blocked, approved, rewrote, added context, or failed. */
  | ({ kind: "hook" } & Omit<Extract<AgentEvent, { type: "hookRan" }>, "type">)
  /** Earlier context was summarized, or old tool outputs cleared; `summary` is what the model kept. */
  | ({ kind: "compacted" } & Omit<Extract<AgentEvent, { type: "compacted" }>, "type">)
  /** A thread finished a turn and is ready for the next message. */
  | { kind: "turnEnd"; turn: number; ms: number }
  /** The agent proposed a scheduled thread; `threadId` is the one it created once confirmed. */
  | {
      kind: "scheduleProposal";
      proposal: ScheduleProposal;
      state: ScheduleProposalState;
      threadId: AgentId | null;
      /** The recurring schedule confirming it made. */
      recurringId?: string;
    }
  /** This scheduled thread's trigger was met (or it was run now) and it started. */
  /** `origin`: the recurring schedule it's a run of, by name. */
  | { kind: "scheduleFired"; reason: string; origin?: string }
  /** A reminder this thread's agent set went off; `setBy`: whose turn set it, in a shared project. */
  | { kind: "reminder"; message: string; setBy?: MemberId }
  /** The agent reported a problem with its task or environment. */
  | { kind: "problem"; report: ProblemReport }
  /** The agent saved, updated or removed a project memory entry (`remember`, `forget`). */
  | ({ kind: "memory" } & Omit<Extract<AgentEvent, { type: "memoryChanged" }>, "type">)
  /** The user shared one of their terminals with the thread's agents, or stopped. */
  | { kind: "terminalShared"; processId: ProcessId; shared: boolean }
  /**
   * A layout suggested for the work: by the agent (`suggest_layout`), or by a person to everyone in
   * a shared project (`person`; `by` is who, absent for the host's own user).
   */
  | { kind: "layout"; suggestion: LayoutSuggestion; person: boolean; by?: MemberId }
  /** The agent proposed adding an MCP server; `addedAs` is the name it was added under. */
  | { kind: "mcpServerProposal"; proposal: McpServerProposal; state: McpServerProposalState; addedAs: string | null }
  | { kind: "outcome"; outcome: Outcome }
  /** Shared projects (docs/multiplayer/protocol.md §9.7): a turn running in `loop`'s Muon paused. */
  | { kind: "turnPaused"; turn: number; reason: PauseReason; loop: MemberId }
  /** `to` continued `from`'s turn on their own account. */
  | { kind: "turnTakenOver"; turn: number; from: MemberId; to: MemberId }
  /** The turn waits at a step because `member`'s budget on the host's keys is used up. */
  | { kind: "waitingForBudget"; member: MemberId }
  /** This scheduled thread's run due at `due` was missed: its payer was offline. */
  | { kind: "scheduleRunMissed"; due: number };

export type QuestionState = "pending" | "answered" | "skipped";

export type ScheduleProposalState = "pending" | "confirmed" | "cancelled";

export type McpServerProposalState = "pending" | "added" | "cancelled";

export interface WidgetRun {
  ok: boolean;
  summary: string;
}

/** A message the user sent while the agent was working, not yet delivered. */
export interface QueuedMessage {
  id: string;
  text: string;
  mode: MessageMode;
  attachments: Attachment[];
  at: number;
  /** Who queued it, in a shared project; absent for the host's own user. */
  by?: MemberId;
}

/** A turn of a shared project that stopped because its person's Muon went away or ran out of budget. */
export interface PausedTurn {
  turn: number;
  reason: PauseReason;
  /** Whose Muon was running it. */
  loop: MemberId;
  at: number;
}

/** `key` is the seq of the event that created the item (unique, chronological); `at` its time. */
export type TranscriptItem = ItemBody & { key: string; at: number };
export type TranscriptItemKind = TranscriptItem["kind"];
export type LayoutItem = Extract<TranscriptItem, { kind: "layout" }>;

/** Follow-up requests suggested after a turn, and the project's test command if it has an obvious one. */
export interface NextStepsSuggested {
  turn: number;
  prompts: string[];
  testCommand: string | null;
}

export interface AgentState {
  info: AgentInfo;
  status: AgentStatus;
  activity: string | null;
  turn: number;
  usage: Usage;
  /** How full its context is, from the latest `contextUsed`; null until the first reply. */
  context: ContextUsage | null;
  outcome: Outcome | null;
  pendingPermission: PermissionRequest | null;
  pendingQuestion: QuestionRequest | null;
  /** Messages sent while it was working, in the order sent, until delivered or withdrawn. */
  queued: QueuedMessage[];
  children: AgentId[];
  transcript: TranscriptItem[];
  /** Seq of the spawn event; orders agents against transcript items. */
  spawnSeq: number;
  /** When the agent was spawned. */
  startedAt: number;
  /** Start of the current active stretch, or null while inactive. */
  activeSince: number | null;
  /** When the current status and activity began ("Thinking", "Running tests"); null before any. */
  activitySince: number | null;
  /** Active time accumulated over finished stretches. */
  activeMs: number;
  /** When the agent last stopped being active. */
  endedAt: number | null;
  /** Moved to Done. Only threads (thread/fork/context) are archived; subagents follow their root. */
  archived: boolean;
  /** When it was last archived; null while not archived. */
  archivedAt: number | null;
  /** Archived by the engine after inactivity rather than by the user. */
  archivedAutomatically: boolean;
  /** Kept on top of the tree and never auto-archived. Only threads are pinned. */
  pinned: boolean;
  /** The sidebar folder a thread is in; null at the top level (and for subagents). */
  folderId: string | null;
  /** Artifacts the user deleted, by path, with the seq of the deletion. */
  deletedArtifacts: Record<string, number>;
  /** Its task list, in order (the `tasks` tool, edited by it or the user). */
  tasks: TrackedTask[];
  /** Runs of its own steps it folded with `collapse_steps`, in the order it did. */
  collapses: StepsCollapse[];
  /** Who the thread is shared with (external agents so far), in the order they joined. */
  participants: Participant[];
  /** Everyone who ever joined, by id, so replies from someone who left still show who wrote them. */
  everJoined: Record<string, Participant>;
  /** Set for a scheduled thread: waiting for its trigger, blocked, or (state "fired") started. */
  schedule: Schedule | null;
  /** Reminders its agent set that haven't gone off. */
  reminders: Reminder[];
  /** Problems its agent reported with its task or environment (`report_problem`), oldest first. */
  problems: ProblemReport[];
  /** The last layout suggested in it, by its agent or a person, whether or not the user took it. */
  layoutSuggestion: LayoutItem | null;
  /** What the user might do after the turn `turn` (`nextStepsSuggested`): the latest suggestions. */
  nextSteps: NextStepsSuggested | null;
  /** Shared projects: whose Muon ran each turn, by turn; turns the host ran itself aren't here. */
  loops: Record<number, MemberId>;
  /** Its paused turn, until someone resumes, takes over or stops it. */
  paused: PausedTurn | null;
  /** A queued or scheduled turn waiting for its person to come online. */
  waitingFor: { turn: number; member: MemberId } | null;
  /** A thread's branch against the project's (`mergeChecked`); null until there's something to say. */
  merge: MergeState | null;
  /** Every model call this agent made, in order, with its duration and tokens. */
  modelCalls: ModelCallRecord[];
  /** The last merge the user asked for: pending while its agent prepares it, then how it ended. */
  mergeRequest: MergeRequestState | null;
}

/** One model call, from a `modelCall` event. */
export interface ModelCallRecord {
  /** `provider:model`, as the request asked for it. */
  model: string;
  /** What the call took, in milliseconds. */
  durationMs: number;
  /** This call's tokens. */
  usage: Usage;
  /** Why the call failed, when it did. */
  error: string | null;
}

/** A merge request (`mergeRequested`, `mergeRequestEnded`); `seq` is its latest event's. */
export type MergeRequestState = { kind: "pending"; target: string; seq: number } | { kind: "ended"; end: MergeRequestEnd; seq: number };

/** Muon asking before sending files to an external agent; `decision` is null while unanswered. */
export interface ExternalFileRequest {
  request: FileShareRequest;
  decision: FileShareDecision | null;
  /** The glob "Always allow" saved. */
  rule: string | null;
}

/** Tool calls `fromCallId` through `toCallId` show as one line labeled `summary`. `key`: the event's seq. */
export interface StepsCollapse {
  key: string;
  fromCallId: string;
  toCallId: string;
  summary: string;
}

export interface AgentsState {
  agents: Record<AgentId, AgentState>;
  /** Shell commands agents ran, by id; kept beside agents since a process outlives the call (and agent) that started it. */
  processes: Record<ProcessId, ProcessInfo>;
  lastSeq: number;
  /** Projects shared with you or by you, from the hosts' project items. */
  shared: SharedProjects;
}

export const initialAgentsState: AgentsState = { agents: {}, processes: {}, lastSeq: 0, shared: NO_SHARED_PROJECTS };

const EMPTY_USAGE: Usage = { inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0 };

export function isActive(status: AgentStatus): boolean {
  return ACTIVE_STATUSES.has(status);
}

/** Total active time, including the running stretch if any. */
export function activeDuration(agent: AgentState, now: number): number {
  return agent.activeMs + (agent.activeSince === null ? 0 : now - agent.activeSince);
}

export function applyEvent(state: AgentsState, env: Envelope): AgentsState {
  if (env.seq <= state.lastSeq) return state;
  const next = { ...state, lastSeq: env.seq };
  const { event, agentId, at } = env;

  if (event.type === "spawned") {
    const agents = { ...state.agents, [agentId]: spawn(event.agent, env.seq, at) };
    const parentId = event.agent.parentId;
    const parent = parentId ? agents[parentId] : undefined;
    if (parentId && parent && !parent.children.includes(agentId)) {
      agents[parentId] = { ...parent, children: [...parent.children, agentId] };
    }
    return { ...next, agents };
  }

  if (event.type === "deleted") {
    return { ...next, agents: withoutThread(state.agents, agentId), processes: withoutThreadProcesses(state.processes, agentId) };
  }

  // Logs written by an older engine replay old-shaped processes.
  if (event.type === "processUpdated") return { ...next, processes: { ...state.processes, [event.process.id]: normalizeProcess(event.process) } };

  const agent = state.agents[agentId];
  if (!agent) return next;
  return { ...next, agents: { ...state.agents, [agentId]: withLoop(reduceAgent(agent, env), env.loop) } };
}

/** Notes whose Muon ran the current turn, from the first of its events that says. */
function withLoop(agent: AgentState, loop: MemberId | undefined): AgentState {
  if (!loop || agent.loops[agent.turn] !== undefined) return agent;
  return { ...agent, loops: { ...agent.loops, [agent.turn]: loop } };
}

/** Everything but `thread` and the agents under it. Forks of it stay, as top-level threads. */
function withoutThread(agents: Record<AgentId, AgentState>, thread: AgentId): Record<AgentId, AgentState> {
  return Object.fromEntries(Object.entries(agents).filter(([, a]) => a.info.id !== thread && a.info.rootId !== thread));
}

function withoutThreadProcesses(processes: Record<ProcessId, ProcessInfo>, thread: AgentId): Record<ProcessId, ProcessInfo> {
  return Object.fromEntries(Object.entries(processes).filter(([, p]) => p.threadId !== thread));
}

export function applyEvents(state: AgentsState, envs: readonly Envelope[]): AgentsState {
  return envs.reduce(applyEvent, state);
}

/** The engine's starting history. Its `lastSeq` also covers deltas merged into earlier events. */
export function applySnapshot(state: AgentsState, snapshot: Snapshot): AgentsState {
  const next = { ...applyEvents(state, snapshot.events), shared: applyProjectEvents(state.shared, snapshot.projectEvents ?? []) };
  return snapshot.lastSeq > next.lastSeq ? { ...next, lastSeq: snapshot.lastSeq } : next;
}

function spawn(info: AgentInfo, seq: number, at: number): AgentState {
  return {
    info,
    status: "idle",
    activity: null,
    turn: 0,
    usage: EMPTY_USAGE,
    context: null,
    outcome: null,
    pendingPermission: null,
    pendingQuestion: null,
    queued: [],
    children: [],
    transcript: [],
    spawnSeq: seq,
    startedAt: at,
    activeSince: null,
    activitySince: null,
    activeMs: 0,
    endedAt: null,
    archived: false,
    archivedAt: null,
    archivedAutomatically: false,
    pinned: false,
    folderId: null,
    deletedArtifacts: {},
    tasks: [],
    collapses: [],
    participants: [],
    everJoined: {},
    schedule: null,
    reminders: [],
    problems: [],
    layoutSuggestion: null,
    nextSteps: null,
    loops: {},
    paused: null,
    waitingFor: null,
    merge: null,
    modelCalls: [],
    mergeRequest: null,
  };
}

function reduceAgent(agent: AgentState, { event, seq, at, by }: Envelope): AgentState {
  const meta = { key: String(seq), at };
  switch (event.type) {
    case "spawned":
    case "deleted": // Handled in applyEvent: they add and remove agents.
    case "processUpdated": // Handled in applyEvent: processes are kept beside agents.
    case "noteLeft": // Engine bookkeeping: the notice sent with it is what the user sees.
    case "notesRead":
      return agent;
    case "hookRan": {
      // A hook that let things pass unchanged isn't news; one that decided, rewrote, added context or failed is.
      const { type: _type, ...run } = event;
      const notable = !run.ok || run.decision !== null || run.rewrote || run.addedContext;
      return notable ? push(agent, { kind: "hook", ...run, ...meta }) : agent;
    }
    case "status": {
      // The live line times what's happening now, so a new status or activity starts its clock again.
      const changed = event.status !== agent.status || event.activity !== agent.activity;
      const next = { ...transition(agent, event.status, at), activity: event.activity, activitySince: changed ? at : agent.activitySince };
      const turnEnded = agent.info.kind !== "subagent" && agent.activeSince !== null && event.status === "idle";
      return turnEnded ? push(next, { kind: "turnEnd", turn: agent.turn, ms: at - agent.activeSince!, ...meta }) : next;
    }
    case "configured":
      return { ...agent, info: { ...agent.info, options: event.options } };
    case "userMessage": {
      // A new message after an outcome means the agent was resumed: it's running again.
      const started = { ...agent, turn: event.turn, outcome: null, waitingFor: null };
      const skills = event.skills?.length ? { skills: event.skills } : {};
      return push(started, { kind: "user", turn: event.turn, text: event.text, attachments: event.attachments ?? [], ...(by ? { by } : {}), ...skills, ...meta });
    }
    case "textDelta":
      return appendDelta(agent, "text", meta, event.text);
    case "thinkingDelta":
      return appendDelta(agent, "thinking", meta, event.text);
    case "toolStarted":
      return push(agent, { kind: "tool", call: event.call, result: null, finishedAt: null, ...meta });
    case "toolFinished":
      return updateItem(agent, (item) =>
        item.kind === "tool" && item.call.id === event.result.callId ? { ...item, result: event.result, finishedAt: at } : null,
      );
    case "cited":
      return { ...agent, transcript: withCitation(agent.transcript, event.sources) };
    case "permissionRequested":
      return push(
        { ...agent, pendingPermission: event.request },
        { kind: "permission", request: event.request, decision: null, ...meta },
      );
    case "permissionResolved": {
      const pendingPermission = agent.pendingPermission?.id === event.requestId ? null : agent.pendingPermission;
      return updateItem({ ...agent, pendingPermission }, (item) =>
        item.kind === "permission" && item.request.id === event.requestId ? { ...item, decision: event.decision } : null,
      );
    }
    case "questionAsked":
      return push(
        { ...agent, pendingQuestion: event.request },
        { kind: "question", request: event.request, answers: null, state: "pending", ...meta },
      );
    case "questionAnswered": {
      const pendingQuestion = agent.pendingQuestion?.id === event.requestId ? null : agent.pendingQuestion;
      const state: QuestionState = event.answers ? "answered" : "skipped";
      return updateItem({ ...agent, pendingQuestion }, (item) =>
        item.kind === "question" && item.request.id === event.requestId ? { ...item, answers: event.answers, state } : null,
      );
    }
    case "usage":
      return { ...agent, usage: event.usage };
    case "checkpoint":
      return push(agent, { kind: "checkpoint", turn: event.turn, sha: event.sha, ...meta });
    case "notice":
      return push(agent, { kind: "notice", message: event.message, ...meta });
    case "turnInterrupted":
      return push(agent, { kind: "notice", message: event.message, interrupted: true, ...meta });
    case "retrying": {
      const notice = { kind: "notice" as const, message: event.message, retryAt: event.retryAt, offline: event.offline, ...meta };
      return { ...agent, transcript: withRetryNotice(agent.transcript, notice) };
    }
    case "stepRestarted":
      return { ...agent, transcript: dropStreamed(agent.transcript, event.discarded) };
    case "approvalsPending":
      return push(agent, { kind: "notice", message: event.message, approvals: true, ...meta });
    case "contextUsed":
      return { ...agent, context: event.context };
    case "modelCall":
      return {
        ...agent,
        modelCalls: [
          ...agent.modelCalls,
          { model: event.model, durationMs: event.durationMs, usage: event.usage, error: event.error ?? null },
        ],
      };
    case "compacted": {
      const { type: _type, ...compaction } = event;
      return push(agent, { kind: "compacted", ...compaction, ...meta });
    }
    case "tasksChanged":
      return { ...agent, tasks: trackTasks(agent.tasks, event.tasks, agent.transcript.at(-1)?.key ?? null) };
    case "nextStepsSuggested":
      return { ...agent, nextSteps: { turn: event.turn, prompts: event.prompts ?? [], testCommand: event.testCommand ?? null } };
    case "stepsCollapsed":
      return { ...agent, collapses: [...agent.collapses, { key: meta.key, fromCallId: event.fromCallId, toCallId: event.toCallId, summary: event.summary }] };
    case "pinned":
      return { ...agent, pinned: event.pinned };
    case "movedToFolder":
      return { ...agent, folderId: event.folderId };
    case "retitled":
      return { ...agent, info: { ...agent.info, title: event.title } };
    case "artifactDeleted":
      return { ...agent, deletedArtifacts: { ...agent.deletedArtifacts, [event.path]: seq } };
    case "fileFocused":
      return push(agent, { kind: "focus", path: event.path, ...meta });
    case "fileDiscarded":
      return push(agent, { kind: "discarded", path: event.path, ...meta });
    case "widgetShown": {
      const updated = updateItem(agent, (item) =>
        item.kind === "widget" && item.widget.id === event.widget.id ? { ...item, widget: event.widget } : null,
      );
      return updated !== agent ? updated : push(agent, { kind: "widget", widget: event.widget, submitted: null, runs: {}, ...meta });
    }
    case "widgetSubmitted":
      return updateItem(agent, (item) =>
        item.kind === "widget" && item.widget.id === event.widgetId
          ? { ...item, submitted: event.values, widget: { ...item.widget, waiting: false } }
          : null,
      );
    case "widgetCommandRan":
      return updateItem(agent, (item) =>
        item.kind === "widget" && item.widget.id === event.widgetId
          ? { ...item, runs: { ...item.runs, [event.command]: { ok: event.ok, summary: event.summary } } }
          : null,
      );
    case "widgetDismissed": {
      // Gone from the pinned bar and the transcript alike; its `show_widget` call stays hidden.
      const transcript = agent.transcript.filter((item) => !(item.kind === "widget" && item.widget.id === event.widgetId));
      return transcript.length === agent.transcript.length ? agent : { ...agent, transcript };
    }
    case "messageQueued":
      return {
        ...agent,
        queued: [
          ...agent.queued,
          { id: event.messageId, text: event.text, mode: event.mode, attachments: event.attachments ?? [], at, ...(by ? { by } : {}) },
        ],
      };
    case "messageDelivered":
    case "messageCancelled":
      return { ...agent, queued: agent.queued.filter((m) => m.id !== event.messageId) };
    case "archived":
      return event.archived
        ? { ...agent, archived: true, archivedAt: at, archivedAutomatically: event.automatic }
        : { ...agent, archived: false, archivedAt: null, archivedAutomatically: false };
    case "participantJoined":
      return {
        ...agent,
        participants: [...agent.participants.filter((p) => p.id !== event.participant.id), event.participant],
        everJoined: { ...agent.everJoined, [event.participant.id]: event.participant },
      };
    case "participantLeft":
      return { ...agent, participants: agent.participants.filter((p) => p.id !== event.participantId) };
    case "mentionSent":
      return push(agent, { kind: "mention", text: event.text, to: event.to, attachments: event.attachments ?? [], ...meta });
    case "externalReplyStarted":
      return push(agent, {
        ...newReply(event.messageId, event.participantId),
        ...(event.question ? { question: event.question } : {}),
        ...meta,
      });
    case "externalMessage": {
      const ended = { text: event.text, status: event.status, error: event.error, received: event.files ?? [] };
      const updated = updateReply(agent, event.messageId, (item) => ({ ...item, ...ended }));
      return updated !== agent
        ? updated
        : push(agent, { ...newReply(event.messageId, event.participantId), ...ended, ...meta });
    }
    case "externalFilesRequested":
      return updateReply(agent, event.messageId, (item) => ({
        ...item,
        fileRequests: [...item.fileRequests, { request: event.request, decision: null, rule: null }],
      }));
    case "externalFilesResolved":
      return updateReply(agent, event.messageId, (item) => ({
        ...item,
        fileRequests: item.fileRequests.map((r) =>
          r.request.id === event.requestId ? { ...r, decision: event.decision, rule: event.rule ?? null } : r,
        ),
      }));
    case "externalFilesSent":
      return updateReply(agent, event.messageId, (item) => ({
        ...item,
        sent: [...item.sent, ...event.files],
        skipped: [...item.skipped, ...(event.skipped ?? [])],
      }));
    case "scheduled":
    case "scheduleChanged":
      return { ...agent, schedule: event.schedule };
    case "scheduleBlocked":
      return agent.schedule ? { ...agent, schedule: { ...agent.schedule, state: "blocked", blockedReason: event.reason } } : agent;
    case "scheduleFired": {
      const schedule = agent.schedule && { ...agent.schedule, state: "fired" as const, blockedReason: undefined };
      const origin = agent.schedule?.recurring?.title;
      return push({ ...agent, schedule }, { kind: "scheduleFired", reason: event.reason, ...(origin && { origin }), ...meta });
    }
    case "scheduleProposed":
      return push(agent, { kind: "scheduleProposal", proposal: event.proposal, state: "pending", threadId: null, ...meta });
    case "scheduleProposalResolved":
      return updateItem(agent, (item) =>
        item.kind === "scheduleProposal" && item.proposal.id === event.proposalId
          ? {
              ...item,
              state: event.threadId || event.recurringId ? "confirmed" : "cancelled",
              threadId: event.threadId,
              ...(event.recurringId && { recurringId: event.recurringId }),
            }
          : null,
      );
    case "reminderSet": {
      const { reminder } = event;
      const known = agent.reminders.some((r) => r.id === reminder.id);
      const reminders = known ? agent.reminders.map((r) => (r.id === reminder.id ? reminder : r)) : [...agent.reminders, reminder];
      return { ...agent, reminders };
    }
    case "reminderFired": {
      const setBy = agent.reminders.find((r) => r.id === event.reminderId)?.setBy;
      const reminders = agent.reminders.filter((r) => r.id !== event.reminderId);
      return push({ ...agent, reminders }, { kind: "reminder", message: event.message, ...(setBy && { setBy }), ...meta });
    }
    case "reminderCancelled":
      return { ...agent, reminders: agent.reminders.filter((r) => r.id !== event.reminderId) };
    case "problemReported":
      return push({ ...agent, problems: [...agent.problems, event.report] }, { kind: "problem", report: event.report, ...meta });
    case "mcpServerProposed":
      return push(agent, { kind: "mcpServerProposal", proposal: event.proposal, state: "pending", addedAs: null, ...meta });
    case "mcpServerProposalResolved":
      return updateItem(agent, (item) =>
        item.kind === "mcpServerProposal" && item.proposal.id === event.proposalId
          ? { ...item, state: event.addedAs ? "added" : "cancelled", addedAs: event.addedAs }
          : null,
      );
    case "layoutSuggested":
    case "layoutShared": {
      const person = event.type === "layoutShared";
      const item: LayoutItem = { kind: "layout", suggestion: event.suggestion, person, ...(person && by ? { by } : {}), ...meta };
      return push({ ...agent, layoutSuggestion: item }, item);
    }
    case "memoryChanged": {
      const { type: _type, ...change } = event;
      return push(agent, { kind: "memory", ...change, ...meta });
    }
    case "terminalShared":
      return push(agent, { kind: "terminalShared", processId: event.processId, shared: event.shared, ...meta });
    // Shared projects (docs/multiplayer/protocol.md §9.7, §9.9, §9.11).
    case "turnPaused":
      return push(
        { ...agent, paused: { turn: event.turn, reason: event.reason, loop: event.loop, at } },
        { kind: "turnPaused", turn: event.turn, reason: event.reason, loop: event.loop, ...meta },
      );
    case "turnResumed":
      return { ...agent, paused: null };
    case "turnTakenOver":
      return push(
        { ...agent, paused: null, waitingFor: null },
        { kind: "turnTakenOver", turn: event.turn, from: event.from, to: event.to, ...meta },
      );
    case "turnWaiting":
      return { ...agent, waitingFor: { turn: event.turn, member: event.for } };
    case "waitingForBudget":
      return push(agent, { kind: "waitingForBudget", member: event.member, ...meta });
    case "scheduleRunMissed":
      return push(agent, { kind: "scheduleRunMissed", due: event.due, ...meta });
    // Comments (M2) and people's file edits (M3) aren't shown yet.
    case "commented":
    case "commentRemoved":
    case "fileEdited":
      return agent;
    case "finished":
      return push(
        { ...transition(agent, statusForOutcome(event.outcome), at), outcome: event.outcome, activity: null },
        { kind: "outcome", outcome: event.outcome, ...meta },
      );
    case "mergeChecked":
      return { ...agent, merge: event.state };
    case "mergeRequested":
      return { ...agent, mergeRequest: { kind: "pending", target: event.target, seq } };
    case "mergeRequestEnded":
      return { ...agent, mergeRequest: { kind: "ended", end: event.end, seq } };
    case "conflictsSentToAgent":
      return push(agent, { kind: "notice", message: event.message, ...meta });
  }
}

export function statusForOutcome(outcome: Outcome): AgentStatus {
  switch (outcome.kind) {
    case "done":
      return "done";
    case "failed":
      return "failed";
    case "cancelled":
      return "cancelled";
  }
}

/** Changes status and keeps the active-time bookkeeping consistent. */
function transition(agent: AgentState, status: AgentStatus, at: number): AgentState {
  const wasActive = agent.activeSince !== null;
  const nowActive = isActive(status);
  if (nowActive && !wasActive) return { ...agent, status, activeSince: at };
  if (!nowActive && wasActive) {
    return { ...agent, status, activeSince: null, activeMs: agent.activeMs + (at - agent.activeSince!), endedAt: at };
  }
  return { ...agent, status };
}

function push(agent: AgentState, item: TranscriptItem): AgentState {
  const transcript = [...agent.transcript, item];
  carryWorktreeCount(agent.transcript, transcript, null, item);
  return { ...agent, transcript };
}

/**
 * Streamed text continues the last item of the same kind; anything in between starts a new one.
 * The hot path while streaming: one native copy of the array, a new last item, every other item
 * shared, so selectors and caches keyed on the transcript or its items still see what changed.
 */
function appendDelta(agent: AgentState, kind: "text" | "thinking", meta: { key: string; at: number }, text: string): AgentState {
  const last = agent.transcript.at(-1);
  if (last?.kind === kind) return { ...agent, transcript: replaceAt(agent.transcript, agent.transcript.length - 1, { ...last, text: last.text + text }) };
  return push(agent, { kind, text, ...meta });
}

/** A copy of `transcript` with item `i` replaced. */
function replaceAt(transcript: TranscriptItem[], i: number, item: TranscriptItem): TranscriptItem[] {
  const next = transcript.slice();
  next[i] = item;
  carryWorktreeCount(transcript, next, transcript[i], item);
  return next;
}

/** Replaces the most recent item for which `update` returns a value. */
type ExternalReply = Extract<ItemBody, { kind: "external" }>;

function newReply(messageId: string, participantId: string): ExternalReply {
  return {
    kind: "external",
    messageId,
    participantId,
    text: "",
    status: "replying",
    error: null,
    sent: [],
    skipped: [],
    received: [],
    fileRequests: [],
  };
}

/** Update the external reply `messageId`; unchanged when it isn't there. */
function updateReply(agent: AgentState, messageId: string, update: (item: ExternalReply) => ExternalReply): AgentState {
  return updateItem(agent, (item) => (item.kind === "external" && item.messageId === messageId ? { ...item, ...update(item) } : null));
}

function updateItem(agent: AgentState, update: (item: TranscriptItem) => TranscriptItem | null): AgentState {
  for (let i = agent.transcript.length - 1; i >= 0; i--) {
    const replaced = update(agent.transcript[i]);
    if (replaced) return { ...agent, transcript: replaceAt(agent.transcript, i, replaced) };
  }
  return agent;
}

// ---- Selectors -------------------------------------------------------------

export interface AgentNode {
  agent: AgentState;
  depth: number;
}

/** Top-level threads of a project, newest first. */
export function selectThreads(state: AgentsState, projectId: ProjectId | null): AgentState[] {
  return Object.values(state.agents)
    // Forks of a deleted thread have no parent left: they show at the top level.
    .filter((a) => (a.info.parentId === null || !state.agents[a.info.parentId]) && a.info.projectId === projectId)
    .sort((a, b) => b.info.createdAt - a.info.createdAt);
}

/** Threads not moved to Done: pinned ones first, each group newest first. */
export function selectActiveThreads(state: AgentsState, projectId: ProjectId | null): AgentState[] {
  return selectThreads(state, projectId)
    .filter((a) => !a.archived)
    .sort((a, b) => Number(b.pinned) - Number(a.pinned));
}

/** Threads moved to Done, most recently archived first. */
export function selectDoneThreads(state: AgentsState, projectId: ProjectId | null): AgentState[] {
  return selectThreads(state, projectId)
    .filter((a) => a.archived)
    .sort((a, b) => (b.archivedAt ?? 0) - (a.archivedAt ?? 0));
}

/** True when the agent's thread is in Done; subagents follow their root. */
export function isDone(state: AgentsState, agent: AgentState): boolean {
  return state.agents[agent.info.rootId]?.archived ?? false;
}

/**
 * An agent and all its descendants, depth-first in spawn order. Returns new
 * node objects, so derive it with useMemo from `s.agents` rather than inside
 * a store selector (a fresh array every read makes React re-render forever).
 */
export function selectTree(agents: Record<AgentId, AgentState>, rootId: AgentId): AgentNode[] {
  const out: AgentNode[] = [];
  const visit = (id: AgentId, depth: number) => {
    const agent = agents[id];
    if (!agent) return;
    out.push({ agent, depth });
    agent.children.forEach((child) => visit(child, depth + 1));
  };
  visit(rootId, 0);
  return out;
}

/** Agents waiting on the user, outside Done. */
export function selectNeedsYou(state: AgentsState, projectId: ProjectId | null): AgentState[] {
  return Object.values(state.agents).filter(
    (a) => a.status === "waiting" && a.info.projectId === projectId && !isDone(state, a),
  );
}

/** Agents running outside Done. */
export function selectRunningCount(state: AgentsState, projectId: ProjectId | null): number {
  return Object.values(state.agents).filter(
    (a) => isActive(a.status) && a.info.projectId === projectId && !isDone(state, a),
  ).length;
}

/**
 * The turn a thread just finished, while it sits idle outside Done: the moment to ask
 * whether it's done. Null for subagents and context agents (those are archived automatically).
 */
export function finishedTurn(agent: AgentState): number | null {
  const { kind } = agent.info;
  if ((kind !== "thread" && kind !== "fork") || agent.archived || agent.status !== "idle") return null;
  for (let i = agent.transcript.length - 1; i >= 0; i--) {
    const item = agent.transcript[i];
    if (item.kind === "turnEnd") return item.turn === agent.turn ? item.turn : null;
    // The user wrote after the turn ended (e.g. to an external agent): not done yet.
    if (item.kind === "user" || item.kind === "mention") return null;
  }
  return null;
}

/** The latest checkpoint turn of an agent, used as the default fork point. */
export function latestCheckpointTurn(agent: AgentState): number | null {
  for (let i = agent.transcript.length - 1; i >= 0; i--) {
    const item = agent.transcript[i];
    if (item.kind === "checkpoint") return item.turn;
  }
  return null;
}

/** True when `id` is `ancestorId` or one of its descendants. */
export function isWithin(state: AgentsState, ancestorId: AgentId, id: AgentId): boolean {
  for (let cur: AgentId | null = id; cur; cur = state.agents[cur]?.info.parentId ?? null) {
    if (cur === ancestorId) return true;
  }
  return false;
}

/**
 * Changes whenever an agent in the thread may have touched files: a finished
 * tool call, a checkpoint or a discard. Used to refresh views of the worktree.
 */
export function selectWorktreeVersion(state: AgentsState, rootId: AgentId): number {
  let version = 0;
  for (const { agent } of selectTree(state.agents, rootId)) version += worktreeCount(agent.transcript);
  return version;
}

/**
 * Items that may have touched files, per transcript. Panels run `selectWorktreeVersion` on every
 * store update, so the count is cached by transcript identity, and the reducer carries it to the
 * next transcript when it appends or replaces an item, without a rescan.
 */
const worktreeCounts = new WeakMap<readonly TranscriptItem[], number>();

function touchesWorktree(item: TranscriptItem): boolean {
  return (item.kind === "tool" && item.result !== null) || item.kind === "checkpoint" || item.kind === "discarded";
}

function worktreeCount(transcript: readonly TranscriptItem[]): number {
  let count = worktreeCounts.get(transcript);
  if (count === undefined) {
    count = 0;
    for (const item of transcript) if (touchesWorktree(item)) count++;
    worktreeCounts.set(transcript, count);
  }
  return count;
}

/** `next` is `prev` with `removed` swapped for `added` (either may be null): carry a cached count over. */
function carryWorktreeCount(prev: readonly TranscriptItem[], next: readonly TranscriptItem[], removed: TranscriptItem | null, added: TranscriptItem | null) {
  const count = worktreeCounts.get(prev);
  if (count === undefined) return;
  worktreeCounts.set(next, count - (removed && touchesWorktree(removed) ? 1 : 0) + (added && touchesWorktree(added) ? 1 : 0));
}

/** Whether a conversation in the thread is about this file. */
export function selectIsFocusFile(state: AgentsState, rootId: AgentId, path: string): boolean {
  return state.agents[rootId]?.transcript.some((item) => item.kind === "focus" && item.path === path) ?? false;
}

/** A shared host's project item, live (the `projectEvent` engine event). */
export function applyProjectItem(state: AgentsState, envelope: ProjectEnvelope): AgentsState {
  return { ...state, shared: applyProjectEvents(state.shared, [envelope]) };
}
