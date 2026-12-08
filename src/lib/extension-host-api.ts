// The postMessage contract between Muon and sandboxed extension frames
// (docs/extensions-design.md §8 and §19; §18 lists it as built). The host bridge
// (src/features/extensions/host/) and the frame SDK (src-tauri/extension-sdk/) both
// follow it, so names, shapes and the permission each call needs live in one place.
//
// Three kinds of message, each tagged `muon: 1`:
// - calls `{ id, method, params }`, answered by a reply with the same id. Frames call the
//   host (`HostMethods`); the host calls frames too (`FrameMethods`: init, commands, hooks).
// - replies `{ id, result }` or `{ id, error }`.
// - events `{ event, data }`, host to frame only (`FrameEvents`).
import type {
  AgentId,
  AgentKind,
  AgentOptions,
  AgentStatus,
  ExtensionCommandOutput,
  FetchRequest,
  FetchResponse,
  HookEvent,
  HookInput,
  HookOutput,
  JsonValue,
  MergeState,
  PermissionDecision,
  ProjectId,
  ProviderSummary,
  Question,
  QuestionAnswer,
  Task,
  TaskId,
  TaskOp,
  Usage,
  ContextUsage,
} from "./protocol";

export const HOST_PROTOCOL_VERSION = 1;

export const HOST_LIMITS = {
  /** Per frame; more is answered with `rate_limited`. */
  callsPerSecond: 50,
  maxMessageBytes: 1024 * 1024,
  /** A frame that doesn't answer `init` in time shows "This panel failed to load". */
  initTimeoutMs: 10_000,
  /** `muon.storage` per extension. */
  storageBytes: 1024 * 1024,
  /** `ui.notify` per extension; more is answered with `rate_limited`. */
  notificationsPerMinute: 3,
  /** Buttons on one toast. */
  toastActions: 2,
  /** Rows `ui.pick` shows. */
  pickItems: 200,
} as const;

// ---- Permissions --------------------------------------------------------------
// Mirrors CODE_PERMISSIONS and the prefixes in crates/muon-extensions/src/lib.rs.

export type CodePermission =
  | "agents:read"
  | "transcripts:read"
  | "agents:write"
  | "agents:control"
  | "files:read"
  | "files:write"
  | "shell"
  | "settings:write"
  | "clipboard:write"
  | "threads:organize"
  | "notifications"
  /** One exact origin (`network:https://api.acme.dev`), or `network:*` for any. */
  | `network:${string}`
  /** Code hooks for one event, or `hooks:*` for all. */
  | `hooks:${HookEvent | "*"}`;

/**
 * What a host method needs. `network` means `network:<origin of params.url>` or `network:*`;
 * `hooks` means `hooks:<params.event>` or `hooks:*`; null means always allowed, scoped to the
 * extension's own panels, status items, settings and storage.
 */
export type MethodPermission = Exclude<CodePermission, `network:${string}` | `hooks:${string}`> | "network" | "hooks" | null;

/**
 * Core commands code may execute besides its own: these, and `muon.showPanel:<kind>`.
 * - `muon.createBranch` (shell) takes `{ threadId?, name? }` (the active thread, a name from its
 *   title) and opens Muon's Create branch dialog, where the user names the branch and agrees to push
 *   it. It resolves to `{ name, remote, local }`, or null if they cancel.
 * - `muon.mergeThread` (agents:read) takes `{ threadId? }` (the active thread) and opens Muon's merge
 *   confirmation. Nothing merges until the user clicks Merge; then the thread's agent gets the branch
 *   ready and Muon merges it. It resolves to true once merged, false when it wasn't (the agent left
 *   something in the way, the merge was cancelled, a failure), or null if they cancel the dialog.
 */
export const CORE_COMMANDS = ["muon.newThread", "muon.openSettings", "muon.createBranch", "muon.mergeThread"] as const;
export const SHOW_PANEL_COMMAND_PREFIX = "muon.showPanel:";

// ---- Wire messages ------------------------------------------------------------

export type HostErrorCode = "permission_denied" | "not_found" | "invalid" | "rate_limited" | "internal";

export interface HostError {
  code: HostErrorCode;
  message: string;
}

export interface CallMessage<M extends string = string, P = unknown> {
  muon: typeof HOST_PROTOCOL_VERSION;
  id: number;
  method: M;
  params: P;
}

export type ReplyMessage<R = unknown> =
  | { muon: typeof HOST_PROTOCOL_VERSION; id: number; result: R }
  | { muon: typeof HOST_PROTOCOL_VERSION; id: number; error: HostError };

export type EventMessage = {
  [E in keyof FrameEvents]: { muon: typeof HOST_PROTOCOL_VERSION; event: E; data: FrameEvents[E] };
}[keyof FrameEvents];

/** Frame to host. */
export type HostCall = { [M in HostMethod]: CallMessage<M, HostMethods[M]["params"]> }[HostMethod];

/** Host to frame. */
export type FrameCall = { [M in FrameMethod]: CallMessage<M, FrameMethods[M]["params"]> }[FrameMethod];

// ---- Frame to host calls -------------------------------------------------------

type Call<P, R> = { params: P; result: R };

export interface HostMethods {
  "agents.list": Call<{ projectId?: ProjectId }, AgentSummary[]>;
  "agents.get": Call<{ agentId: AgentId }, AgentSummary | null>;
  /** Starts `agentEvent` events; text and tool events also need transcripts:read. */
  "agents.subscribe": Call<Record<string, never>, null>;
  "agents.unsubscribe": Call<Record<string, never>, null>;
  "agents.transcript": Call<{ agentId: AgentId }, TranscriptItem[]>;
  "agents.send": Call<{ agentId: AgentId; text: string; mode?: "queue" | "steer" }, null>;
  /**
   * `base`: a branch or commit its worktree starts at. `folder`: names from the top level, found
   * (ignoring case) or made. `mode`: Ask or Auto-edit; the project's default otherwise.
   */
  "agents.startThread": Call<
    { projectId: ProjectId; prompt: string; model?: string; base?: string; folder?: string[]; mode?: ConfigurableMode },
    AgentId
  >;
  "agents.stop": Call<{ agentId: AgentId }, null>;
  /** Reopens a stopped or archived thread. */
  "agents.resume": Call<{ agentId: AgentId }, null>;
  "agents.fork": Call<{ agentId: AgentId; turn: number }, AgentId>;
  /** A `waiting` event's `requestId`; `answers: null` skips the questions. */
  "agents.answerQuestion": Call<{ requestId: string; answers: QuestionAnswer[] | null }, null>;
  /** A `waiting` event's `requestId`. */
  "agents.resolvePermission": Call<{ requestId: string; decision: PermissionDecision }, null>;
  /** Never to Full auto: `mode` takes Ask or Auto-edit only, for every extension. */
  "agents.configure": Call<{ agentId: AgentId; options: Partial<ConfigurableOptions> }, null>;
  /** The agent's task list (the `tasks` tool). */
  "agents.tasks": Call<{ agentId: AgentId }, Task[]>;
  /** Applied in order, all or nothing; the agent hears about it at its next step. */
  "agents.editTasks": Call<{ agentId: AgentId; ops: TaskOp[] }, null>;
  /** Names a thread, as renaming it by hand does: it isn't named automatically again. */
  "agents.rename": Call<{ agentId: AgentId; title: string }, null>;
  /** Moves a thread to Done (stopping it), or back. */
  "agents.archive": Call<{ agentId: AgentId; archived: boolean }, null>;
  /** `folder`: names from the top level, found (ignoring case) or made; null is the top level. */
  "agents.moveToFolder": Call<{ agentId: AgentId; folder: string[] | null }, null>;
  "agents.pin": Call<{ agentId: AgentId; pinned: boolean }, null>;
  "files.list": Call<{ threadId: AgentId }, string[]>;
  /** Worktree and `artifact:` paths. */
  "files.read": Call<{ threadId: AgentId; path: string }, string>;
  "files.write": Call<{ threadId: AgentId; path: string; text: string }, null>;
  /** In the thread's worktree, with the bash tool's timeout and output caps. */
  "shell.run": Call<{ threadId: AgentId; command: string }, ExtensionCommandOutput>;
  /** `actions` (up to HOST_LIMITS.toastActions) run commands the extension may execute, on a click. */
  "ui.toast": Call<{ message: string; kind?: "info" | "success" | "error"; description?: string; actions?: ToastAction[] }, null>;
  /**
   * A system notification naming the extension, while Muon isn't in front and the user has them on
   * (`notifications.native`). Resolves to whether it was sent; over the rate limit, `rate_limited`.
   */
  "ui.notify": Call<{ title: string; body?: string }, boolean>;
  /** Own marks only (`contributes.threadMarks`), on a thread the extension can see. */
  "ui.setThreadMark": Call<{ agentId: AgentId; markId: string; on: boolean }, null>;
  /** Own panels only: a count on its icon in the activity bar; 0 clears it. */
  "ui.setBadge": Call<{ panelId: string; count: number }, null>;
  /** Muon's picker, naming the extension. Resolves to the chosen item's `value` (or label), or null. */
  "ui.pick": Call<{ title: string; items: PickItem[]; placeholder?: string }, string | null>;
  /** Muon's confirmation, naming the extension. Resolves to whether the user confirmed. */
  "ui.confirm": Call<{ title: string; message?: string; confirmLabel?: string }, boolean>;
  /** Muon's one-line text box, naming the extension. Resolves to the text, or null if cancelled. */
  "ui.input": Call<{ title: string; message?: string; value?: string; placeholder?: string }, string | null>;
  /** Own panels only. */
  "ui.openPanel": Call<{ panelId: string; params?: JsonValue }, null>;
  "ui.openFile": Call<{ threadId: AgentId; path: string; line?: number }, null>;
  /** Shows the agent's conversation; with `taskId`, scrolled to where that task last changed. */
  "ui.openAgent": Call<{ agentId: AgentId; taskId?: TaskId }, null>;
  /**
   * http(s) only. Opens where the user's `links.openIn` setting says, as Muon's own links do: usually
   * Muon's browser panel, or the default browser. The user confirms links outside the extension's
   * `network:` grants first.
   */
  "ui.openUrl": Call<{ url: string }, null>;
  /** This panel's tab title. */
  "ui.setTitle": Call<{ title: string }, null>;
  /** Own status items only; null hides it. */
  "ui.setStatus": Call<{ itemId: string; text: string | null }, null>;
  /** Own commands and CORE_COMMANDS. */
  "commands.execute": Call<{ commandId: string; args?: JsonValue }, JsonValue>;
  /**
   * `main` only. Lists a command in ⌘K while it's registered and the page is alive; choosing it
   * calls the frame's `command` with `name: id`. `id` is local; ⌘K shows it as `<extensionId>.<id>`.
   */
  "commands.register": Call<RuntimeCommand, null>;
  "commands.unregister": Call<{ id: string }, null>;
  /** Own keys; any key with settings:write. */
  "settings.get": Call<{ key: string }, JsonValue>;
  /** Own keys; any key with settings:write. */
  "settings.set": Call<{ key: string; value: JsonValue }, null>;
  "storage.get": Call<{ key: string }, JsonValue>;
  "storage.set": Call<{ key: string; value: JsonValue }, null>;
  "storage.delete": Call<{ key: string }, null>;
  "storage.keys": Call<Record<string, never>, string[]>;
  /** Every provider this project can see, with its models and whether it runs locally. */
  "providers.list": Call<Record<string, never>, ProviderSummary[]>;
  "net.fetch": Call<FetchRequest, FetchResponse>;
  "clipboard.writeText": Call<{ text: string }, null>;
  /** `main` only. The host later calls `hook` with the returned id. */
  "hooks.on": Call<{ event: HookEvent; matcher: string | null }, { registrationId: string }>;
  "hooks.off": Call<{ registrationId: string }, null>;
}

export type HostMethod = keyof HostMethods;

/** The permission each host method needs; the bridge checks it before every call. */
export const HOST_METHOD_PERMISSIONS: { readonly [M in HostMethod]: MethodPermission } = {
  "agents.list": "agents:read",
  "agents.get": "agents:read",
  "agents.subscribe": "agents:read",
  "agents.unsubscribe": null,
  "agents.transcript": "transcripts:read",
  "agents.send": "agents:write",
  "agents.startThread": "agents:write",
  "agents.stop": "agents:control",
  "agents.resume": "agents:control",
  "agents.fork": "agents:control",
  "agents.answerQuestion": "agents:control",
  "agents.resolvePermission": "agents:control",
  "agents.configure": "agents:control",
  "agents.tasks": "agents:read",
  "agents.editTasks": "agents:control",
  "agents.rename": "threads:organize",
  "agents.archive": "threads:organize",
  "agents.moveToFolder": "threads:organize",
  "agents.pin": "threads:organize",
  "files.list": "files:read",
  "files.read": "files:read",
  "files.write": "files:write",
  "shell.run": "shell",
  "ui.toast": null,
  "ui.openPanel": null,
  "ui.openFile": null,
  "ui.openAgent": "agents:read",
  "ui.openUrl": null,
  "ui.setTitle": null,
  "ui.setStatus": null,
  "ui.notify": "notifications",
  // Own marks and panels; the mark's thread must be one the extension sees.
  "ui.setThreadMark": null,
  "ui.setBadge": null,
  // Muon draws them and names the extension; the user answers.
  "ui.pick": null,
  "ui.confirm": null,
  "ui.input": null,
  "commands.execute": null,
  // Only the extension's own handler runs, so registering needs nothing.
  "commands.register": null,
  "commands.unregister": null,
  // Own keys need nothing; other keys need settings:write, checked per key.
  "settings.get": null,
  "settings.set": null,
  "storage.get": null,
  "storage.set": null,
  "storage.delete": null,
  "storage.keys": null,
  "providers.list": null,
  "net.fetch": "network",
  "clipboard.writeText": "clipboard:write",
  "hooks.on": "hooks",
  "hooks.off": null,
};

// ---- Host to frame calls and events --------------------------------------------

export interface FrameMethods {
  /** First message to every frame; it must answer within HOST_LIMITS.initTimeoutMs. */
  init: Call<{ extension: { id: string; version: string }; context: FrameContext; theme: ThemeState }, null>;
  /** `main` only: a `code` command, or a registered one (`name` is its local id), was chosen. */
  command: Call<{ name: string; args: JsonValue }, JsonValue>;
  /** `main` only: a registered code hook fired. A null result means proceed. */
  hook: Call<{ registrationId: string; input: HookInput }, HookOutput | null>;
}

export type FrameMethod = keyof FrameMethods;

export interface FrameEvents {
  context: FrameContext;
  theme: ThemeState;
  /** After `agents.subscribe`. */
  agentEvent: AgentEventLite;
  /** Own keys, and every key with settings:write. */
  settingChanged: { key: string; value: JsonValue };
}

// ---- Shapes -------------------------------------------------------------------

/** A toast's button: runs one of the extension's commands, or a core one it may execute. */
export interface ToastAction {
  label: string;
  command: string;
  args?: JsonValue;
}

/** A row of `ui.pick`. */
export interface PickItem {
  label: string;
  description?: string;
  /** What the pick resolves to; the label when absent. */
  value?: string;
}

/** A command a `main` page registers at runtime (`muon.commands.register`). */
export interface RuntimeCommand {
  /** Local to the extension: letters, digits, `.`, `-` and `_`. */
  id: string;
  title: string;
  /** ⌘K shows "<category>: <title>"; defaults to the extension's name. */
  category?: string;
  /** `lucide:<name>`. */
  icon?: string;
  /** Shown only while this holds: `thread` (a thread is active) or `project` (a project tab is in front). */
  when?: "thread" | "project";
}

/** Where a frame is mounted. Updated as the active thread changes for scopes "thread" and "project". */
export type FrameContext =
  | { surface: "panel"; panelId: string; projectId?: ProjectId; threadId?: AgentId; params?: JsonValue }
  | {
      surface: "preview";
      previewId: string;
      threadId: AgentId;
      /** `text` for text files, `base64` for binaries; `version` increases on every change. */
      file: { path: string; text?: string; base64?: string; version: number };
    }
  | { surface: "main" };

/** The live CSS token values; the SDK applies them and the `dark` class. */
export interface ThemeState {
  dark: boolean;
  tokens: Record<string, string>;
}

/** The permission modes an extension may set: Full auto, where nothing asks, is the user's alone. */
export type ConfigurableMode = Exclude<AgentOptions["mode"], "fullAuto">;

export type ConfigurableOptions = Omit<AgentOptions, "mode"> & { mode: ConfigurableMode };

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

export interface AgentSummary {
  id: AgentId;
  parentId: AgentId | null;
  projectId: ProjectId;
  title: string;
  kind: AgentKind;
  status: AgentStatus;
  activity: string | null;
  model: string;
  costUsd: number;
  startedAt: number;
  branch: string | null;
  /** Its color, 0–7: the `--agent-<n>` token. */
  color: number;
  /** Threads only: moved to Done. Subagents follow their thread. */
  archived: boolean;
  /** What it waits on the user for, if anything. */
  waiting: WaitingFor | null;
}

export type AgentEventLite =
  | { type: "spawned" | "status" | "finished"; agent: AgentSummary }
  /** It asked the user something; a `status` event follows once it's answered. */
  | ({ type: "waiting"; agentId: AgentId } & WaitingFor)
  /** A turn ended and its work was saved as a checkpoint. */
  | { type: "checkpoint"; agentId: AgentId; turn: number }
  /** It (or, in a shared project, a person) changed a file in the thread; `path` needs transcripts:read. */
  | { type: "fileEdited"; agentId: AgentId; path?: string }
  /** Its branch against the project's, when that changed; null when there's nothing to compare with. */
  | { type: "merge"; agentId: AgentId; state: MergeState | null }
  /** A project's files on disk, memory or context document changed: only which project. */
  | { type: "filesChanged" | "memoryChanged" | "contextChanged"; projectId: ProjectId }
  /** A project's skills changed; null: skills every project has (personal ones, an extension's). */
  | { type: "skillsChanged"; projectId: ProjectId | null }
  /** Its task list changed: the whole list, as `agents.tasks` would read it. */
  | { type: "tasks"; agentId: AgentId; tasks: Task[] }
  /** Its cumulative usage changed, after each model call. */
  | { type: "usage"; agentId: AgentId; usage: Usage }
  /** How full its context is, after a reply or a compaction. */
  | { type: "contextUsed"; agentId: AgentId; context: ContextUsage }
  /** One model call finished: its duration, tokens and any error. */
  | { type: "modelCall"; agentId: AgentId; model: string; durationMs: number; usage: Usage; error?: string }
  /** Needs transcripts:read. */
  | { type: "text"; agentId: AgentId; text: string }
  /** Needs transcripts:read. */
  | { type: "tool"; agentId: AgentId; name: string; title: string; ok?: boolean };

export type TranscriptItem =
  | { kind: "user" | "assistant"; at: number; text: string }
  | { kind: "tool"; at: number; name: string; title: string; ok: boolean | null };
