// The kinds of dockable panels, their parameters, identity and titles.
import { artifactLabel } from "@/features/artifacts/kind";
import { hostOf } from "@/features/browser/address";
import { diffSourceKey, diffSourceLabel, type DiffSource } from "@/features/diffs/source";
import type { AgentId, JsonValue, ProcessId, ProjectId } from "@/lib/protocol";
import { fileName } from "@/lib/path";

/** Where to put the cursor when a file opens: a line, optionally a column range to highlight. */
export interface FileTarget {
  line: number;
  startColumn?: number;
  endColumn?: number;
}

/**
 * What a panel shows. Panels whose thread id is optional follow the workspace's
 * active thread; with an id they stay on that thread. Likewise for project ids
 * and the tab's project.
 */
export type PanelSpec =
  | { kind: "threads" }
  | { kind: "fileTree"; threadId?: AgentId }
  /** With `newProject`, its composer starts a new project instead of a thread here. */
  | { kind: "newThread"; newProject?: boolean }
  | { kind: "agent"; agentId: AgentId }
  | { kind: "project"; projectId?: ProjectId }
  /** Who's in a shared project (docs/multiplayer/ux.md §10); the tab's project without an id. */
  | { kind: "people"; projectId?: ProjectId }
  /** A team's servers and the projects on them, once signed in with the company (docs/multiplayer/sso.md). */
  | { kind: "team" }
  /**
   * What the thread and the project together: the thread's changed files and its branches and
   * history. One panel, two sections. With `turn`, only what that turn changed (between checkpoints).
   * `projectId` says which project; the tab's without it.
   */
  | { kind: "sourceControl"; rootId?: AgentId; turn?: number; projectId?: ProjectId }
  /** The skills agents in a project get (features/skills); the tab's project without an id. */
  | { kind: "skills"; projectId?: ProjectId }
  /** One skill's SKILL.md, from the Skills panel; `name` is the skill's, for the tab. */
  | { kind: "skill"; projectId: ProjectId; path: string; name: string }
  /**
   * One file between two commits of a project, from the Git panel: `from` absent for a file new
   * in `to`. `label` says which change it is, e.g. a short commit id or "main…feature".
   */
  | { kind: "gitDiff"; projectId: ProjectId; path: string; from?: string; to: string; label: string }
  /** `view: "changes"` shows the file's diff instead, for a file a conversation is about. */
  | { kind: "file"; agentId: AgentId; path: string; target?: FileTarget; view?: "changes" }
  | { kind: "diff"; agentId: AgentId; path: string; source?: DiffSource }
  | { kind: "search"; threadId?: AgentId }
  | { kind: "artifact"; agentId: AgentId; path: string }
  | { kind: "artifacts"; rootId?: AgentId }
  /** Without a thread (none active either), the processes of the tab's project. */
  | { kind: "processes"; threadId?: AgentId }
  /** One process's output, as a terminal. */
  | { kind: "process"; processId: ProcessId }
  /**
   * The user's own shell in a thread's folder. Opened without a process, it starts one in the
   * active thread and keeps both ids; `agentId` (the thread) closes it with its thread.
   */
  | { kind: "terminal"; processId?: ProcessId; agentId?: AgentId }
  /**
   * A panel an extension contributes, in a sandboxed frame. Its scope decides whether it follows
   * the active thread or the tab's project; `title` is the contributed title, for the tab.
   */
  | { kind: "extension"; extensionId: string; panelId: string; threadId?: AgentId; projectId?: ProjectId; params?: JsonValue; title?: string }
  /**
   * A web page, in a native webview over the panel (features/browser). `url` is the page it
   * shows, kept as it navigates so a restored layout reopens it; without one it starts blank.
   * `icon` is the page's favicon URL, for the tab.
   */
  | { kind: "browser"; url?: string; icon?: string };

export type PanelKind = PanelSpec["kind"];
export type SpecOf<K extends PanelKind> = Extract<PanelSpec, { kind: K }>;

/** How a panel's tab behaves, stored beside its spec in dockview's panel params. */
export interface TabFlags {
  /**
   * Preview tabs (italic) are reused by the next open of their kind until kept by a
   * double-click or use. Always written, which is how migrated layouts are told apart.
   */
  preview: boolean;
  /** Pinned tabs sit at the start of their group, with no close button. */
  pinned?: boolean;
}

export type PanelParams = PanelSpec & TabFlags;

export const PANEL_KINDS: readonly PanelKind[] = [
  "threads",
  "fileTree",
  "newThread",
  "agent",
  "project",
  "people",
  "team",
  "sourceControl",
  "skills",
  "skill",
  "gitDiff",
  "file",
  "diff",
  "search",
  "artifact",
  "artifacts",
  "processes",
  "process",
  "terminal",
  "extension",
  "browser",
];

/** Kinds that need nothing to show: closed, they can be shown again from ⌘K, a group's + menu or the empty dock. */
export const STANDALONE_KINDS = ["threads", "fileTree", "sourceControl", "artifacts", "processes", "search", "project", "skills", "people", "team", "browser", "terminal"] as const satisfies readonly PanelKind[];
export type StandaloneKind = (typeof STANDALONE_KINDS)[number];

/** Kinds that open as a reusable preview until kept. */
export const PREVIEW_KINDS: ReadonlySet<PanelKind> = new Set(["agent", "file", "artifact", "diff", "gitDiff", "process", "skill"]);

/** Two specs with the same key show the same thing; opening one focuses the other. */
export function panelKey(spec: PanelSpec): string {
  switch (spec.kind) {
    case "agent":
      return `agent:${spec.agentId}`;
    case "file":
    case "artifact":
      return `${spec.kind}:${spec.agentId}:${spec.path}`;
    case "diff":
      return `diff:${spec.agentId}:${spec.path}${diffSourceKey(spec.source)}`;
    case "gitDiff":
      return `gitDiff:${spec.projectId}:${spec.from ?? ""}..${spec.to}:${spec.path}`;
    case "fileTree":
    case "search":
    case "processes":
      return `${spec.kind}:${spec.threadId ?? "active"}`;
    case "process":
      return `process:${spec.processId}`;
    // Each open from a menu starts another shell, as "New terminal" does elsewhere.
    case "terminal":
      return `terminal:${spec.processId ?? "new"}`;
    case "extension":
      return `extension:${spec.extensionId}/${spec.panelId}:${spec.threadId ?? spec.projectId ?? "active"}`;
    case "sourceControl":
      return `sourceControl:${spec.rootId ?? "active"}${spec.turn ? `:turn${spec.turn}` : ""}`;
    case "artifacts":
      return `${spec.kind}:${spec.rootId ?? "active"}`;
    case "project":
    case "people":
    case "skills":
      return `${spec.kind}:${spec.projectId ?? "active"}`;
    case "skill":
      return `skill:${spec.path}`;
    // Opening a page that's already open focuses it; a new blank tab focuses a blank one.
    case "browser":
      return `browser:${spec.url ?? ""}`;
    default:
      return spec.kind;
  }
}

const STATIC_TITLES: Partial<Record<PanelKind, string>> = {
  threads: "Threads",
  fileTree: "Files",
  newThread: "New thread",
  project: "Project",
  people: "Multiplayer",
  team: "Team",
  sourceControl: "Source control",
  skills: "Skills",
  search: "Search",
  artifacts: "Artifacts",
  processes: "Processes",
  process: "Process",
  terminal: "Terminal",
  browser: "Browser",
};

/** A title for places that can't render live state (agent tabs render their own). */
export function panelTitle(spec: PanelSpec, agentTitle?: string): string {
  switch (spec.kind) {
    case "agent":
      return agentTitle ?? "Agent";
    case "file":
      return fileName(spec.path);
    case "diff":
      return `${fileName(spec.path)} (${diffSourceLabel(spec.source)})`;
    case "gitDiff":
      return `${fileName(spec.path)} (${spec.label})`;
    case "sourceControl":
      return spec.turn ? `Turn ${spec.turn} changes` : "Source control";
    case "artifact":
      return artifactLabel(spec.path);
    case "extension":
      return spec.title ?? spec.panelId;
    case "skill":
      return spec.name;
    case "browser":
      return hostOf(spec.url) ?? "Browser";
    default:
      return STATIC_TITLES[spec.kind] ?? spec.kind;
  }
}

export function isPanelParams(value: unknown): value is PanelParams {
  return typeof value === "object" && value !== null && PANEL_KINDS.includes((value as { kind?: PanelKind }).kind as PanelKind);
}
