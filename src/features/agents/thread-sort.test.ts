import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, AgentStatus, Envelope, ThreadFolder } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import { buildFolderTree } from "./folders";
import { lastActivityAt, sortThreads, sortThreadsTree, threadStatusRank } from "./thread-sort";

function info(id: string, opts: { title?: string; createdAt?: number; parentId?: string | null } = {}): AgentInfo {
  const parentId = opts.parentId ?? null;
  return {
    id,
    parentId,
    rootId: parentId ?? id,
    projectId: "p1",
    kind: parentId ? "subagent" : "thread",
    title: opts.title ?? id,
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: opts.createdAt ?? 0,
  };
}

function buildAgents(events: [string, number, AgentEvent][]) {
  const envs: Envelope[] = events.map(([agentId, at, event], i) => ({ seq: i + 1, agentId, at, event }));
  return applyEvents(initialAgentsState, envs).agents;
}

const spawn = (
  id: string,
  at: number,
  opts: { title?: string; createdAt?: number; parentId?: string | null } = {},
): [string, number, AgentEvent] => [id, at, { type: "spawned", agent: info(id, { createdAt: at, ...opts }) }];

const status = (id: string, at: number, s: AgentStatus): [string, number, AgentEvent] => [
  id,
  at,
  { type: "status", status: s, activity: null },
];

const folder = (id: string, name: string, order: number, parentId: string | null = null): ThreadFolder => ({
  id,
  name,
  parentId,
  order,
});

describe("sortThreads", () => {
  it("sorts by newest, oldest, name, activity, and status", () => {
    const agents = buildAgents([
      spawn("t1", 100, { title: "Zulu" }),
      spawn("t2", 200, { title: "alpha" }),
      spawn("t3", 300, { title: "Beta" }),
      // t1 gets a late user message at 500 and starts waiting; t2 is working at 400.
      ["t1", 500, { type: "userMessage", turn: 1, text: "hi" }],
      status("t1", 500, "waiting"),
      status("t2", 400, "working"),
      status("t3", 300, "idle"),
    ]);
    const list = [agents.t1, agents.t2, agents.t3];

    expect(sortThreads(list, "newest", agents).map((t) => t.info.id)).toEqual(["t3", "t2", "t1"]);
    expect(sortThreads(list, "oldest", agents).map((t) => t.info.id)).toEqual(["t1", "t2", "t3"]);
    expect(sortThreads(list, "name", agents).map((t) => t.info.id)).toEqual(["t2", "t3", "t1"]);
    expect(sortThreads(list, "activity", agents).map((t) => t.info.id)).toEqual(["t1", "t2", "t3"]);
    expect(sortThreads(list, "status", agents).map((t) => t.info.id)).toEqual(["t1", "t2", "t3"]);
  });

  it("includes subagent activity and status when ranking a thread", () => {
    const agents = buildAgents([
      spawn("t1", 100),
      spawn("s1", 150, { parentId: "t1" }),
      status("s1", 600, "waiting"),
      spawn("t2", 200),
      status("t2", 250, "working"),
    ]);
    expect(lastActivityAt(agents.t1, agents)).toBe(600);
    expect(threadStatusRank(agents.t1, agents)).toBe(0);
    expect(sortThreads([agents.t2, agents.t1], "status", agents).map((t) => t.info.id)).toEqual(["t1", "t2"]);
  });

  it("keeps Done threads ordered by archivedAt for newest", () => {
    const agents = buildAgents([
      spawn("t1", 100),
      spawn("t2", 200),
      ["t2", 300, { type: "archived", archived: true, automatic: false }],
      ["t1", 400, { type: "archived", archived: true, automatic: false }],
    ]);
    expect(sortThreads([agents.t1, agents.t2], "newest", agents, { done: true }).map((t) => t.info.id)).toEqual([
      "t1",
      "t2",
    ]);
  });
});

describe("sortThreadsTree", () => {
  it("sorts threads inside folders and sorts sibling folders by name, activity, or status", () => {
    const agents = buildAgents([
      spawn("t1", 100, { title: "Zeta" }),
      spawn("t2", 200, { title: "Alpha" }),
      spawn("t3", 300, { title: "Middle" }),
      ["t1", 101, { type: "movedToFolder", folderId: "f2" }],
      ["t2", 201, { type: "movedToFolder", folderId: "f2" }],
      ["t3", 301, { type: "movedToFolder", folderId: "f1" }],
      status("t1", 900, "waiting"),
    ]);
    // Manual order: f1 ("Zebra", order 0) before f2 ("Docs", order 1).
    const folders = [folder("f1", "Zebra", 0), folder("f2", "Docs", 1)];
    const tree = buildFolderTree(folders, [agents.t1, agents.t2, agents.t3]);

    const byNewest = sortThreadsTree(tree, "newest", agents);
    expect(byNewest.folders.map((n) => n.folder.id)).toEqual(["f1", "f2"]);
    expect(byNewest.folders[1].threads.map((t) => t.info.id)).toEqual(["t2", "t1"]);

    const byName = sortThreadsTree(tree, "name", agents);
    expect(byName.folders.map((n) => n.folder.id)).toEqual(["f2", "f1"]);
    expect(byName.folders[0].threads.map((t) => t.info.id)).toEqual(["t2", "t1"]);

    const byActivity = sortThreadsTree(tree, "activity", agents);
    expect(byActivity.folders.map((n) => n.folder.id)).toEqual(["f2", "f1"]);
    expect(byActivity.folders[0].threads.map((t) => t.info.id)).toEqual(["t1", "t2"]);

    const byStatus = sortThreadsTree(tree, "status", agents);
    expect(byStatus.folders.map((n) => n.folder.id)).toEqual(["f2", "f1"]);
  });
});
