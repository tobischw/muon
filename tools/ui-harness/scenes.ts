// What workspace.html shows for `?view=`: each view gives the fixture threads what they need (a
// transcript, tasks, a pending question) and canned engine answers, then lays out the dock.
import type { DockviewApi } from "dockview-react";
import { placePanel } from "@/features/workspace/placement";
import { clickView, showView, sidebarGroup } from "@/features/workspace/sidebar/sidebar-group";
import type { ArtifactFile, ChangedFile, FileVersions, ProcessInfo } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { responses } from "./tauri-stub";
import { BRANCHES, FLAKY, FLAKY_PERMISSION, FLAKY_QUESTION, LANDING, LANDING_TASKS, RIVER, TICKETS } from "./transcripts";

const now = Date.now();

function patch(id: string, fields: Partial<AgentState>): void {
  useAgents.setState((s) => ({ agents: { ...s.agents, [id]: { ...s.agents[id], ...fields } } }));
}

const tasks = (titles: string[], done: number): AgentState["tasks"] =>
  titles.map((title, i) => ({
    id: i + 1,
    title,
    detail: null,
    status: i < done ? "done" : i === done ? "in_progress" : "pending",
    note: null,
    changeKey: null,
  }));

const CHANGES: ChangedFile[] = [
  { path: "site/src/app-shot/AppShot.tsx", status: "modified", additions: 31, deletions: 18 },
  { path: "site/src/app-shot/ActivityBar.tsx", status: "added", additions: 64, deletions: 0 },
  { path: "site/src/app-shot/StackCards.tsx", status: "added", additions: 52, deletions: 0 },
  { path: "site/src/app-shot/timeline.ts", status: "modified", additions: 12, deletions: 4 },
];

const APP_SHOT_BEFORE = `export function AppShot({ clock }: AppShotProps) {
  return (
    <Window>
      <TitleBar />
      <div className="flex min-h-0 flex-1">
        <ThreadsPanel clock={clock} />
        <AgentPanel clock={clock} />
        <TasksPanel clock={clock} />
      </div>
    </Window>
  );
}
`;

const APP_SHOT_AFTER = `export function AppShot({ clock }: AppShotProps) {
  return (
    <Window>
      <TitleBar />
      <div className="flex min-h-0 flex-1 gap-2 bg-sidebar p-2">
        <ActivityBar badges={badgesAt(clock)} />
        <Card>
          <ThreadsPanel clock={clock} />
        </Card>
        <Card className="flex-1">
          <AgentPanel clock={clock} />
        </Card>
      </div>
    </Window>
  );
}
`;

const VERSIONS: Record<string, FileVersions> = {
  "site/src/app-shot/AppShot.tsx": { path: "site/src/app-shot/AppShot.tsx", original: APP_SHOT_BEFORE, modified: APP_SHOT_AFTER },
};

const BOARD = "src-tauri/resources/extensions/muon.ticket-board/board.js";

const CAN_DROP_BEFORE = `/**
 * Where a dragged card may land. \`target\` is \`{ status, before? }\`: the column and the card it
 * would go before (null for the end).
 */
export function canDrop(drag, target) {
  const foreign = target.before && target.before.agentId !== drag.agentId;
  return !(foreign && target.status === drag.task.status);
}

/** The \`{ agentId, ops }\` a drop makes, or null when it's refused. */
export function planDrop(lists, drag, target) {
  if (!canDrop(drag, target)) return null;
  const list = lists.find((l) => l.agentId === drag.agentId);
  const before = target.before?.task.id ?? null;
  return { agentId: drag.agentId, ops: dropOps(list.tasks, drag.task.id, target.status, before) };
}
`;

const CAN_DROP_AFTER = `/**
 * Where a dragged card may land. \`target\` is \`{ status, lane?, before? }\`: the column, the thread
 * of the swimlane (when grouped by thread) and the card it would go before (null for the end).
 * A card stays on its own list: never into another thread's lane.
 */
export function canDrop(drag, target) {
  if (target.lane && target.lane !== drag.threadId) return false;
  const foreign = target.before && target.before.agentId !== drag.agentId;
  return !(foreign && target.status === drag.task.status);
}

/** The \`{ agentId, ops }\` a drop makes, or null when it's refused. \`lists\` are unfiltered. */
export function planDrop(lists, drag, target) {
  if (!canDrop(drag, target)) return null;
  const list = lists.find((l) => l.agentId === drag.agentId);
  if (!list) return null;
  const before = target.before && target.before.agentId === drag.agentId ? target.before.task.id : null;
  return { agentId: drag.agentId, ops: dropOps(list.tasks, drag.task.id, target.status, before) };
}
`;

const ARTIFACTS: ArtifactFile[] = [
  { path: "plan.md", bytes: 2_240, modifiedAt: now - 3 * 60_000 },
  { path: "layout-notes.md", bytes: 1_380, modifiedAt: now - 6 * 60_000 },
];

/** A thread waiting for the landing page to finish, and a reminder, for the sidebar's Scheduled group. */
function schedule(after: string): void {
  const base = useAgents.getState().agents["t-rebase"];
  const shots: AgentState = {
    ...base,
    info: { ...base.info, id: "t-shots", title: "Screenshot the new hero", createdAt: now - 5 * 60_000 },
    folderId: null,
    activeMs: 0,
    endedAt: null,
    schedule: {
      prompt: "Screenshot the hero in light and dark, desktop and mobile.",
      trigger: [{ type: "afterThreads", threadIds: [after], when: "allDone" }],
      state: "waiting",
      base: { threadId: after, branch: null },
      scheduledBy: after,
    },
  };
  useAgents.setState((s) => ({ agents: { ...s.agents, [shots.info.id]: shots } }));
  patch("t-branches", {
    reminders: [
      {
        id: "r-lts",
        message: "Delete release/0.3",
        trigger: [{ type: "at", time: new Date(new Date().getFullYear() + 1, 2, 1, 9).getTime() }],
        state: "waiting",
      },
    ],
  });
}

/** The landing page thread mid-turn, with its changes and artifacts open beside it. */
function overview(api: DockviewApi, thread: string): void {
  patch(thread, { transcript: LANDING, tasks: tasks(LANDING_TASKS, 3), children: ["s-landing", "s-features"] });
  const answer = { kind: "done", summary: "Answer: The landing page is the Vite site under site/" } as const;
  patch("s-landing", { outcome: answer, transcript: [{ kind: "outcome", outcome: answer, key: "s-landing-end", at: now }] });
  // Two scouts tell the story; the third only made the transcript scroll.
  useAgents.setState((s) => ({ agents: Object.fromEntries(Object.entries(s.agents).filter(([id]) => id !== "s-long")) }));
  schedule(thread);
  responses.list_changes = CHANGES;
  responses.file_versions = ({ path }: { path: string }) => VERSIONS[path] ?? { path, original: "", modified: "" };
  responses.list_artifacts = ARTIFACTS;
  const main = api.panels.find((p) => p.params?.kind === "agent")!;
  const changes = placePanel(api, { kind: "changes" }, { position: { referencePanel: main, direction: "right" } });
  const artifacts = placePanel(api, { kind: "artifacts" }, { position: { referencePanel: changes, direction: "below" } });
  sidebarGroup(api)?.api.setSize({ width: 280 });
  changes.group.api.setSize({ width: 400 });
  artifacts.group.api.setSize({ height: 230 });
  main.api.setActive();
}

/** The ticket board thread with the diff of its last turn open beside it, the sidebar hidden. */
function diff(api: DockviewApi, thread: string): void {
  patch(thread, { transcript: TICKETS });
  responses.file_versions = { path: BOARD, original: CAN_DROP_BEFORE, modified: CAN_DROP_AFTER };
  // The worktree's files, for the menus of the path's segments.
  const folder = BOARD.slice(0, BOARD.lastIndexOf("/"));
  responses.list_files = [BOARD, `${folder}/index.html`, `${folder}/muon-extension.json`, `${folder}/lanes/swimlane.js`, "README.md"];
  clickView(api, { kind: "threads" });
  const main = api.panels.find((p) => p.params?.kind === "agent")!;
  const panel = placePanel(api, { kind: "diff", agentId: thread, path: BOARD }, { keep: true, position: { referencePanel: main, direction: "right" } });
  panel.group.api.setSize({ width: Math.round(api.width * 0.52) });
  main.api.setActive();
}

const ESC = "\x1b";
const dim = (text: string) => `${ESC}[2m${text}${ESC}[22m`;
const red = (text: string) => `${ESC}[31m${text}${ESC}[39m`;
const green = (text: string) => `${ESC}[32m${text}${ESC}[39m`;
const run = (n: number, ok: boolean) =>
  `${dim(`run ${n}`)}  test sync::replays_snapshot ... ${ok ? green("ok") : red("FAILED")}\r\n`;
const LOOP_LOG = [
  `${dim("$")} scripts/loop-test.sh sync 40\r\n`,
  ...[true, true, false, true, true, true, false, true, true, true, true, false].map((ok, i) => run(29 + i, ok)),
  `\r\n${red("thread 'sync::replays_snapshot' panicked at crates/muon-core/src/store.rs:247:9:")}\r\n`,
  `snapshot sync-v1.snap has version 1, expected 2\r\n`,
  `\r\n${dim("40 runs · 7 failed")}\r\n`,
].join("");

/** The flaky test thread waiting on a question and a permission, its test loop open beside it. */
function interactive(api: DockviewApi, thread: string): void {
  const loop: ProcessInfo = {
    id: "p-loop",
    agentId: thread,
    threadId: thread,
    callId: null,
    command: "scripts/loop-test.sh sync 40",
    cwd: "/Users/dev/muon",
    background: true,
    pid: 5120,
    startedAt: now - 4 * 60_000,
    endedAt: null,
    status: { state: "running" },
    ports: [],
  };
  patch(thread, {
    transcript: FLAKY,
    pendingQuestion: FLAKY_QUESTION,
    pendingPermission: FLAKY_PERMISSION,
  });
  useAgents.setState((s) => ({ processes: { ...s.processes, [loop.id]: loop } }));
  responses.process_output = { head: LOOP_LOG, tail: "", omitted: 0, end: LOOP_LOG.length };
  const main = api.panels.find((p) => p.params?.kind === "agent")!;
  const terminal = placePanel(api, { kind: "process", processId: loop.id }, { keep: true, position: { referencePanel: main, direction: "right" } });
  sidebarGroup(api)?.api.setSize({ width: 280 });
  terminal.group.api.setSize({ width: 470 });
  main.api.setActive();
}

/** The branches thread, where the user and then the agent ask River, an external agent. */
function external(api: DockviewApi, thread: string): void {
  patch(thread, { transcript: BRANCHES, activity: "Running git branch -d release/0.4", participants: [RIVER], everJoined: { [RIVER.id]: RIVER } });
  sidebarGroup(api)?.api.setSize({ width: 280 });
}

/** The thread a view is about. */
export function viewThread(view: string | null): string {
  return { diff: "t-tickets", interactive: "t-flaky", external: "t-branches" }[view ?? ""] ?? "t-landing";
}

/** Sets up `view` once the dock is there; unknown views leave the default layout. */
export function applyView(api: DockviewApi, view: string | null, thread: string): void {
  if (view === "files") clickView(api, { kind: "fileTree" });
  if (view === "collapsed") clickView(api, { kind: "threads" });
  if (view === "mixed") {
    placePanel(api, { kind: "search" }, { position: { direction: "right" } });
    showView(api, { kind: "file", agentId: thread, path: "src/landing/Hero.tsx" });
    showView(api, { kind: "agent", agentId: "t-flaky" });
  }
  if (view === "overview") overview(api, thread);
  if (view === "diff") diff(api, thread);
  if (view === "interactive") interactive(api, thread);
  if (view === "external") external(api, thread);
}
