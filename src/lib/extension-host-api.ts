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
  PermissionDecision,
  ProjectId,
  Question,
  QuestionAnswer,
  Task,
  TaskId,
  TaskOp,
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
 * `muon.createBranch` takes `{ threadId?, name? }` (the active thread, a name from its title) and
 * opens Muon's Create branch dialog, where the user names the branch and agrees to push it. It
 * resolves to `{ name, remote, local }`, or null if they cancel.
 */
export const CORE_COMMANDS = ["muon.newThread", "muon.openSettings", "muon.createBranch"] as const;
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
  "agents.startThread": Call<{ projectId: ProjectId; prompt: string; model?: string }, AgentId>;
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
  "files.list": Call<{ threadId: AgentId }, string[]>;
  /** Worktree and `artifact:` paths. */
  "files.read": Call<{ threadId: AgentId; path: string }, string>;
  "files.write": Call<{ threadId: AgentId; path: string; text: string }, null>;
  /** In the thread's worktree, with the bash tool's timeout and output caps. */
  "shell.run": Call<{ threadId: AgentId; command: string }, ExtensionCommandOutput>;
  "ui.toast": Call<{ message: string; kind?: "info" | "success" | "error"; description?: string }, null>;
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
  /** Its task list changed; read it with `agents.tasks`. */
  | { type: "tasks"; agentId: AgentId }
  /** Needs transcripts:read. */
  | { type: "text"; agentId: AgentId; text: string }
  /** Needs transcripts:read. */
  | { type: "tool"; agentId: AgentId; name: string; title: string; ok?: boolean };

export type TranscriptItem =
  | { kind: "user" | "assistant"; at: number; text: string }
  | { kind: "tool"; at: number; name: string; title: string; ok: boolean | null };
