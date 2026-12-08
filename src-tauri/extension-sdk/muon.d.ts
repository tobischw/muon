// Types for muon.js, the Muon extension SDK (docs/extensions-design.md §8, §19).
//
// To type `import { muon } from "muon-ext://localhost/_sdk/muon.js"`, copy this file into your
// project and add:
//   declare module "muon-ext://localhost/_sdk/muon.js" { export * from "./muon"; }
//
// Every call returns a promise that rejects with a MuonError when Muon refuses it (most often
// `permission_denied`: the manifest didn't ask for the permission, or the user didn't grant it).

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type Unsubscribe = () => void;

export type MuonErrorCode = "permission_denied" | "not_found" | "invalid" | "rate_limited" | "internal";

export declare class MuonError extends Error {
  readonly code: MuonErrorCode;
  constructor(code: MuonErrorCode, message: string);
}

// ---- Where the page runs ------------------------------------------------------------------

/** Where this page is mounted. Panels scoped to a thread or project get updates as it changes. */
export type FrameContext =
  | { surface: "panel"; panelId: string; projectId?: string; threadId?: string; params?: Json }
  | {
      surface: "preview";
      previewId: string;
      threadId: string;
      /** `text` for text files, `base64` for binaries; `version` increases on every change. */
      file: { path: string; text?: string; base64?: string; version: number };
    }
  | { surface: "main" };

/** Muon's live design tokens (CSS custom property names without `--`); the SDK applies them. */
export interface ThemeState {
  dark: boolean;
  tokens: Record<string, string>;
}

// ---- Agents -------------------------------------------------------------------------------

export type AgentStatus = "thinking" | "working" | "waiting" | "idle" | "done" | "failed" | "cancelled" | "interrupted";
export type AgentKind = "thread" | "subagent" | "fork" | "context";

export interface AgentSummary {
  id: string;
  parentId: string | null;
  projectId: string;
  title: string;
  kind: AgentKind;
  status: AgentStatus;
  activity: string | null;
  /** Qualified model id, `<provider>:<model>`. */
  model: string;
  /** Spent so far, from the model's list prices; 0 when the price isn't known. */
  costUsd: number;
  startedAt: number;
  branch: string | null;
  /** Its color, 0–7: style with `var(--agent-<n>)`. */
  color: number;
  /** Threads only: moved to Done. Subagents follow their thread. */
  archived: boolean;
  /** What it waits on you for, if anything. */
  waiting: WaitingFor | null;
}

/**
 * What an agent waits on the user for. Answer it with `agents.answerQuestion` or
 * `agents.resolvePermission` and its `requestId` (agents:control).
 */
export interface WaitingFor {
  requestId: string;
  kind: "question" | "permission";
  /** "Needs your permission" or "Has a question": never what it asks. */
  title: string;
  /** transcripts:read only: the prompt's tool, what it would do, and the details. */
  permission?: { tool: string; title: string; detail: string | null };
  /** transcripts:read only: the questions to answer, with their options. */
  questions?: Question[];
}

export interface Question {
  question: string;
  /** A very short label, like "Database". */
  header: string | null;
  options: { label: string; description: string | null }[];
  multiSelect: boolean;
}

export type AgentEventLite =
  | { type: "spawned" | "status" | "finished"; agent: AgentSummary }
  /** It asked you something; a `status` event follows once it's answered. */
  | ({ type: "waiting"; agentId: string } & WaitingFor)
  /** Its task list changed; read it with `agents.tasks`. */
  | { type: "tasks"; agentId: string }
  /** Needs transcripts:read. */
  | { type: "text"; agentId: string; text: string }
  /** Needs transcripts:read. */
  | { type: "tool"; agentId: string; name: string; title: string; ok?: boolean };

export type TranscriptItem =
  | { kind: "user" | "assistant"; at: number; text: string }
  | { kind: "tool"; at: number; name: string; title: string; ok: boolean | null };

export type TaskStatus = "pending" | "in_progress" | "done" | "blocked" | "cancelled";

export interface Task {
  id: number;
  title: string;
  detail: string | null;
  status: TaskStatus;
  /** The outcome, or what it's blocked on. */
  note: string | null;
}

/** One edit to a task list; a batch applies in order, all or nothing. */
export type TaskOp =
  | { op: "set"; tasks: { title: string; detail?: string; status?: TaskStatus; note?: string }[] }
  | { op: "add"; title: string; detail?: string; status?: TaskStatus; before?: number }
  | { op: "update"; id: number; title?: string; detail?: string; status?: TaskStatus; note?: string }
  | { op: "remove"; id: number }
  | { op: "move"; id: number; before?: number };

export interface QuestionAnswer {
  question: string;
  /** Labels of the chosen options. */
  selected: string[];
  /** The user's own answer, instead of or alongside the options. */
  other: string | null;
}

export type PermissionDecision = "allowOnce" | "allowAlways" | "deny";

export interface AgentOptions {
  model: string;
  effort: "low" | "medium" | "high" | "xhigh" | "max";
  mode: "ask" | "autoEdit" | "fullAuto";
}

/** What `agents.configure` may change: Full auto, where nothing asks, is the user's alone. */
export type ConfigurableOptions = Omit<AgentOptions, "mode"> & { mode: "ask" | "autoEdit" };

// ---- Hooks ----------------------------------------------------------------------------------

export type HookEvent =
  | "SessionStart"
  | "UserPromptSubmit"
  | "PreToolUse"
  | "PermissionRequest"
  | "PostToolUse"
  | "Stop"
  | "SubagentStop"
  | "Notification";

/** Claude Code's hook input, snake_case: common fields plus the event's own (`tool_name`, `prompt`, …). */
export interface HookInput {
  session_id: string;
  agent_id: string;
  project_id: string;
  cwd: string;
  hook_event_name: HookEvent;
  [field: string]: Json;
}

/** What a hook returns; nothing (or `{}`) means proceed. */
export interface HookOutput {
  decision?: "allow" | "deny" | "ask" | "block" | null;
  reason?: string | null;
  additionalContext?: string | null;
  updatedInput?: Json;
  updatedPrompt?: string | null;
}

// ---- Other shapes ---------------------------------------------------------------------------

export interface FetchInit {
  method?: string;
  headers?: Record<string, string>;
  body?: string;
}

export interface FetchResponse {
  status: number;
  headers: Record<string, string>;
  text: string;
}

export interface CommandOutput {
  /** null when it was killed (timeout or signal). */
  exitCode: number | null;
  /** stdout and stderr, interleaved and capped like the bash tool's. */
  output: string;
  timedOut: boolean;
}

/** A command `main` registers at runtime; ⌘K lists it as `<extensionId>.<id>`. */
export interface RuntimeCommand {
  /** Letters, digits, `.`, `-` and `_`. */
  id: string;
  title: string;
  category?: string;
  /** `lucide:<name>`. */
  icon?: string;
  /** Show it only while a thread is active, or a project tab is in front. */
  when?: "thread" | "project";
}

// ---- The API ------------------------------------------------------------------------------

export interface Muon {
  /** Resolves once Muon has sent the page its context and theme. */
  readonly ready: Promise<void>;
  /** null until `ready`. */
  readonly extension: { readonly id: string; readonly version: string } | null;
  readonly context: FrameContext | null;
  readonly theme: ThemeState | null;
  onContext(callback: (context: FrameContext) => void): Unsubscribe;
  onTheme(callback: (theme: ThemeState) => void): Unsubscribe;

  agents: {
    /** agents:read */
    list(filter?: { projectId?: string }): Promise<AgentSummary[]>;
    /** agents:read */
    get(agentId: string): Promise<AgentSummary | null>;
    /** agents:read; text and tool events also need transcripts:read. */
    onEvent(callback: (event: AgentEventLite) => void): Unsubscribe;
    /** transcripts:read */
    transcript(agentId: string): Promise<TranscriptItem[]>;
    /** agents:write */
    send(agentId: string, text: string, opts?: { mode?: "queue" | "steer" }): Promise<null>;
    /** agents:write; resolves to the new thread's id. */
    startThread(opts: { projectId: string; prompt: string; model?: string }): Promise<string>;
    /** agents:control */
    stop(agentId: string): Promise<null>;
    /** agents:control: reopens a stopped or archived thread. */
    resume(agentId: string): Promise<null>;
    /** agents:control; resolves to the fork's id. */
    fork(agentId: string, turn: number): Promise<string>;
    /** agents:control: `requestId` from a `waiting` event or `AgentSummary.waiting`; `null` skips the questions. */
    answerQuestion(requestId: string, answers: QuestionAnswer[] | null): Promise<null>;
    /** agents:control: `requestId` from a `waiting` event or `AgentSummary.waiting`. */
    resolvePermission(requestId: string, decision: PermissionDecision): Promise<null>;
    /** agents:control: changes only the given options. `mode: "fullAuto"` is refused with `permission_denied`. */
    configure(agentId: string, options: Partial<ConfigurableOptions>): Promise<null>;
    /** agents:read: the agent's task list. */
    tasks(agentId: string): Promise<Task[]>;
    /** agents:control: the agent hears about it at its next step. */
    editTasks(agentId: string, ops: TaskOp[]): Promise<null>;
  };

  files: {
    /** files:read */
    list(threadId: string): Promise<string[]>;
    /** files:read: worktree paths and `artifact:` paths. */
    read(threadId: string, path: string): Promise<string>;
    /** files:write */
    write(threadId: string, path: string, text: string): Promise<null>;
  };

  shell: {
    /** shell: runs in the thread's worktree with the bash tool's timeout and output caps. */
    run(threadId: string, command: string): Promise<CommandOutput>;
  };

  ui: {
    toast(message: string, opts?: { kind?: "info" | "success" | "error"; description?: string }): Promise<null>;
    /** Own panels only. */
    openPanel(panelId: string, params?: Json): Promise<null>;
    openFile(threadId: string, path: string, line?: number): Promise<null>;
    /** agents:read: shows the agent's conversation; with `taskId`, scrolled to where that task last changed. */
    openAgent(agentId: string, opts?: { taskId?: number }): Promise<null>;
    /**
     * http(s) only. Opens where the user's `links.openIn` setting says, like Muon's own links: usually
     * Muon's browser panel, or their default browser. Outside your `network:` grants the user confirms
     * the URL first; declining rejects with `permission_denied`.
     */
    openUrl(url: string): Promise<null>;
    /** Panels only: this panel's tab title. */
    setTitle(title: string): Promise<null>;
    /** Own status items only, at most 24 characters; null hides it. */
    setStatus(itemId: string, text: string | null): Promise<null>;
  };

  commands: {
    /**
     * Own commands (`<extensionId>.<id>`), `muon.newThread`, `muon.openSettings`, `muon.showPanel:<kind>`
     * and `muon.createBranch` (shell). That one takes `{ threadId?, name? }`, opens Muon's Create branch
     * dialog for the thread (the active one by default), and resolves to `{ name, remote, local }` once
     * the user has made it, or null if they cancel. It never checks anything out.
     */
    execute(commandId: string, args?: Json): Promise<Json>;
    /** Background page only: lists a command in ⌘K while registered. */
    register(command: RuntimeCommand, handler: (args: Json) => Json | void | Promise<Json | void>): Unsubscribe;
  };

  settings: {
    /** Own settings; any setting with settings:write. */
    get<T extends Json = Json>(key: string): Promise<T>;
    /** Own settings; any setting with settings:write. null resets it. */
    set(key: string, value: Json): Promise<null>;
    onChange(callback: (key: string, value: Json) => void): Unsubscribe;
  };

  /** Up to 1 MB per extension, kept across updates. */
  storage: {
    get<T extends Json = Json>(key: string): Promise<T | undefined>;
    set(key: string, value: Json): Promise<null>;
    delete(key: string): Promise<null>;
    keys(): Promise<string[]>;
  };

  net: {
    /** network:<origin> (or network:*); redirects are followed only to granted origins. Responses up to 1 MB. */
    fetch(url: string, init?: FetchInit): Promise<FetchResponse>;
  };

  clipboard: {
    /** clipboard:write */
    writeText(text: string): Promise<null>;
  };

  hooks: {
    /**
     * Background page only; needs hooks:<event> (or hooks:*). `matcher` is a regex over tool names
     * (`bash`, `edit_file|write_file`, `mcp__.*`). Resolves to the function that removes the hook.
     */
    on(
      event: HookEvent,
      matcher: string | null,
      handler: (input: HookInput) => HookOutput | void | Promise<HookOutput | void>,
    ): Promise<() => Promise<unknown>>;
  };

  /** Background page only: handles a manifest `code` command. */
  onCommand(name: string, handler: (args: Json) => Json | void | Promise<Json | void>): Unsubscribe;
}

export declare const muon: Muon;
export default muon;
