// Fixture agents for the harness: one project with threads in every state, subagents (one with a
// long title), a fork, a folder, Done threads, the project context and a selected row.
import type { AgentInfo, AgentKind, AgentStatus, ModelInfo, Outcome, Task, ThreadFolder } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";

export const PROJECT = "muon";
export const SELECTED = "t-tickets";
const OPUS = "anthropic:claude-opus-5-5";
const HAIKU = "anthropic:claude-haiku-5-5";
const now = Date.now();
const min = 60_000;

export const MODELS: ModelInfo[] = [
  model(OPUS, "Claude Opus 5.5"),
  model(HAIKU, "Claude Haiku 5.5"),
];

function model(id: string, label: string): ModelInfo {
  return { id, label, provider: "Anthropic", providerId: "anthropic", note: "curated", available: true, contextWindow: 200_000, pricing: null };
}

export const FOLDERS: ThreadFolder[] = [{ id: "f-git", name: "Git", parentId: null, order: 0 }];

interface Spec {
  id: string;
  title: string;
  kind?: AgentKind;
  parent?: string;
  status: AgentStatus;
  activity?: string;
  outcome?: Outcome;
  /** Minutes of active time; while active it keeps ticking from now. */
  minutes: number;
  /** Minutes ago it started. */
  ago: number;
  model?: string;
  tasks?: [done: number, total: number];
  archived?: boolean;
  pinned?: boolean;
  folder?: string;
}

const SPECS: Spec[] = [
  { id: "ctx", title: "Project context", kind: "context", status: "idle", minutes: 2, ago: 600 },
  {
    id: "t-landing",
    title: "Landing page refresh",
    status: "working",
    activity: "Waiting on Scout: current feature set",
    minutes: 8.5,
    ago: 20,
    tasks: [3, 5],
  },
  {
    id: "s-landing",
    parent: "t-landing",
    kind: "subagent",
    title: "Scout: landing page",
    status: "done",
    outcome: { kind: "done", summary: "Answer: The landing page is the separate Vite + React site under site/, deployed on its own" },
    minutes: 1.2,
    ago: 18,
    model: HAIKU,
  },
  {
    id: "s-features",
    parent: "t-landing",
    kind: "subagent",
    title: "Scout: current feature set",
    status: "working",
    activity: "Reading src/features/agents/AgentRow.tsx",
    minutes: 2.1,
    ago: 3,
    model: HAIKU,
  },
  {
    id: "s-long",
    parent: "t-landing",
    kind: "subagent",
    title: "Scout: every place the sidebar renders a model label or a tree connector",
    status: "done",
    outcome: { kind: "done", summary: "Answer: Two places, AgentRow and FolderBranch; SubagentCard has its own" },
    minutes: 0.8,
    ago: 12,
    model: HAIKU,
  },
  {
    id: "t-flaky",
    title: "Fix flaky sync test",
    status: "waiting",
    activity: "Asks: Delete the old snapshot fixture?",
    minutes: 4.3,
    ago: 30,
  },
  { id: "t-tickets", title: "Ticket board", status: "idle", minutes: 12.6, ago: 90, tasks: [5, 5], pinned: true },
  {
    id: "t-fork",
    parent: "t-tickets",
    kind: "fork",
    title: "Ticket board, with drag to reorder",
    status: "idle",
    minutes: 3.1,
    ago: 40,
  },
  {
    id: "t-settings",
    title: "Move settings into the registry",
    status: "failed",
    outcome: { kind: "failed", error: "cargo test failed: 3 tests in preferences.rs" },
    minutes: 6.7,
    ago: 120,
  },
  {
    id: "t-notes",
    title: "Release notes for 0.4",
    status: "done",
    outcome: { kind: "done", summary: "Wrote CHANGELOG.md for 0.4" },
    minutes: 2.4,
    ago: 200,
  },
  { id: "t-rebase", title: "Rebase onto main", status: "idle", minutes: 1.5, ago: 300, folder: "f-git" },
  {
    id: "t-branches",
    title: "Clean up merged branches",
    status: "working",
    activity: "Running git branch --merged",
    minutes: 0.6,
    ago: 2,
    folder: "f-git",
  },
  { id: "d-1", title: "Onboarding copy pass", status: "idle", minutes: 5, ago: 3000, archived: true },
  { id: "d-2", title: "Dark mode contrast", status: "done", minutes: 9, ago: 5000, archived: true },
  { id: "d-3", title: "Search highlights in the sidebar", status: "idle", minutes: 3, ago: 9000, archived: true },
];

function tasks([done, total]: [number, number]): AgentState["tasks"] {
  return Array.from({ length: total }, (_, i): Task & { changeKey: null } => ({
    id: `task-${i}`,
    title: `Task ${i + 1}`,
    detail: null,
    status: i < done ? "done" : i === done ? "in_progress" : "pending",
    note: null,
    changeKey: null,
  }));
}

function agent(spec: Spec): AgentState {
  const root = spec.parent ? (SPECS.find((s) => s.id === spec.parent)?.parent ?? spec.parent) : spec.id;
  const active = spec.status === "working" || spec.status === "thinking" || spec.status === "waiting";
  const startedAt = now - spec.ago * min;
  const info: AgentInfo = {
    id: spec.id,
    parentId: spec.parent ?? null,
    rootId: root,
    projectId: PROJECT,
    kind: spec.kind ?? "thread",
    title: spec.title,
    color: 0,
    options: { model: spec.model ?? OPUS, effort: "high", mode: "autoEdit" },
    cwd: "/Users/dev/muon",
    branch: null,
    forkedFrom: spec.kind === "fork" && spec.parent ? { agentId: spec.parent, turn: 3 } : null,
    createdAt: startedAt,
  };
  return {
    info,
    status: spec.status,
    activity: spec.activity ?? null,
    turn: 3,
    usage: { inputTokens: 42_000, outputTokens: 3_100, cacheReadTokens: 0, cacheWriteTokens: 0 },
    context: null,
    outcome: spec.outcome ?? null,
    pendingPermission: null,
    pendingQuestion: null,
    queued: [],
    children: SPECS.filter((s) => s.parent === spec.id).map((s) => s.id),
    transcript: spec.outcome ? [{ kind: "outcome", outcome: spec.outcome, key: `${spec.id}-end`, at: now }] : [],
    spawnSeq: 0,
    startedAt,
    activeSince: active ? now - spec.minutes * min : null,
    activeMs: active ? 0 : spec.minutes * min,
    endedAt: active ? null : startedAt + spec.minutes * min,
    archived: spec.archived ?? false,
    archivedAt: spec.archived ? now - (spec.ago - 60) * min : null,
    archivedAutomatically: spec.id === "d-3",
    pinned: spec.pinned ?? false,
    folderId: spec.folder ?? null,
    deletedArtifacts: {},
    tasks: spec.tasks ? tasks(spec.tasks) : [],
    collapses: [],
    participants: [],
    everJoined: {},
    schedule: null,
    reminders: [],
  };
}

export const AGENTS: Record<string, AgentState> = Object.fromEntries(SPECS.map((s) => [s.id, agent(s)]));

/** The subagents shown as transcript cards next to the sidebar. */
export const CARD_AGENTS = ["s-landing", "s-features", "s-long"];
