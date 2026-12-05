import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, AgentStatus, Envelope, ThreadFolder } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentState } from "@/store/agents";
import { buildFolderTree } from "./folders";
import { arrangeThreads, isThreadBusy, isThreadLive, LIVE_GRACE_MS, liveFirst, liveFirstTree, nextGraceEnd } from "./thread-live";
import { sortThreadsTree } from "./thread-sort";

type Step = [string, number, AgentEvent];

function info(id: string, createdAt: number, parentId: string | null = null): AgentInfo {
  return {
    id,
    parentId,
    rootId: parentId ?? id,
    projectId: "p1",
    kind: parentId ? "subagent" : "thread",
    title: id,
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt,
  };
}

const spawn = (id: string, at: number, parentId: string | null = null): Step => [id, at, { type: "spawned", agent: info(id, at, parentId) }];
const status = (id: string, at: number, s: AgentStatus): Step => [id, at, { type: "status", status: s, activity: null }];
const user = (id: string, at: number, text = "go"): Step => [id, at, { type: "userMessage", turn: 1, text }];
const folderIn = (id: string, at: number, folderId: string): Step => [id, at, { type: "movedToFolder", folderId }];

function build(steps: Step[]) {
  const envs: Envelope[] = steps.map(([agentId, at, event], i) => ({ seq: i + 1, agentId, at, event }));
  return applyEvents(initialAgentsState, envs).agents;
}

const ids = (threads: readonly AgentState[]) => threads.map((t) => t.info.id);
const folder = (id: string, order: number): ThreadFolder => ({ id, name: id, parentId: null, order });

describe("isThreadBusy / isThreadLive", () => {
  it("counts thinking, working and waiting, a busy subagent, and queued messages", () => {
    const agents = build([
      spawn("thinking", 1),
      status("thinking", 2, "thinking"),
      spawn("waiting", 1),
      status("waiting", 2, "waiting"),
      spawn("parent", 1),
      spawn("sub", 2, "parent"),
      status("sub", 3, "working"),
      spawn("queued", 1),
      ["queued", 2, { type: "messageQueued", messageId: "m", text: "later", mode: "queue" }],
      spawn("idle", 1),
    ]);
    for (const id of ["thinking", "waiting", "parent", "queued"]) expect(isThreadBusy(agents[id], agents)).toBe(true);
    expect(isThreadBusy(agents.idle, agents)).toBe(false);
  });

  it("keeps a thread that just stopped live for the grace period", () => {
    const agents = build([spawn("t", 0), status("t", 100, "working"), status("t", 1_000, "idle")]);
    expect(isThreadLive(agents.t, agents, 1_000)).toBe(true);
    expect(isThreadLive(agents.t, agents, 1_000 + LIVE_GRACE_MS - 1)).toBe(true);
    expect(isThreadLive(agents.t, agents, 1_000 + LIVE_GRACE_MS)).toBe(false);
  });

  it("never counts a thread that never ran", () => {
    const agents = build([spawn("t", 0)]);
    expect(isThreadLive(agents.t, agents, 1)).toBe(false);
  });
});

describe("liveFirst", () => {
  it("puts live threads first and keeps the given order within each part", () => {
    const agents = build([spawn("a", 1), spawn("b", 2), spawn("c", 3), spawn("d", 4), status("b", 5, "working"), status("d", 5, "waiting")]);
    const order = [agents.a, agents.b, agents.c, agents.d];
    expect(ids(liveFirst(order, agents, 10, "newest"))).toEqual(["b", "d", "a", "c"]);
  });

  it("doesn't move a thread flipping between thinking and working", () => {
    const steps = [spawn("a", 1), spawn("b", 2), status("a", 3, "working"), status("b", 3, "thinking")];
    const before = build(steps);
    const after = build([...steps, status("a", 4, "thinking"), status("b", 4, "working")]);
    const order = (agents: typeof before) => ids(liveFirst([agents.a, agents.b], agents, 5, "newest"));
    expect(order(after)).toEqual(order(before));
  });

  it("orders live threads by turn start under Last active, so new output doesn't swap them", () => {
    const steps = [spawn("a", 1), spawn("b", 2), user("a", 10), status("a", 10, "working"), user("b", 20), status("b", 20, "working")];
    const agents = build([...steps, ["a", 30, { type: "textDelta", text: "late output" }]]);
    // By last activity, a (30) leads; live threads go by turn start instead: b (20) before a (10).
    expect(ids(liveFirst([agents.a, agents.b], agents, 31, "activity"))).toEqual(["b", "a"]);
  });

  it("drops a finished thread to its sorted place once the grace period is over", () => {
    const agents = build([spawn("a", 1), spawn("b", 2), status("a", 3, "working"), status("a", 100, "idle")]);
    const sorted = [agents.b, agents.a];
    expect(ids(liveFirst(sorted, agents, 100 + LIVE_GRACE_MS - 1, "newest"))).toEqual(["a", "b"]);
    expect(ids(liveFirst(sorted, agents, 100 + LIVE_GRACE_MS, "newest"))).toEqual(["b", "a"]);
  });
});

describe("liveFirstTree", () => {
  it("puts live threads first inside each folder and at the top level, keeping folder order", () => {
    const agents = build([
      spawn("f1old", 1),
      spawn("f1new", 2),
      spawn("topOld", 3),
      spawn("topNew", 4),
      folderIn("f1old", 5, "f1"),
      folderIn("f1new", 5, "f1"),
      status("f1old", 6, "working"),
      status("topOld", 6, "waiting"),
    ]);
    const threads = Object.values(agents);
    const sorted = sortThreadsTree(buildFolderTree([folder("f2", 0), folder("f1", 1)], threads), "newest", agents);
    const tree = liveFirstTree(sorted, agents, 7, "newest");
    expect(tree.folders.map((n) => n.folder.id)).toEqual(["f2", "f1"]);
    expect(ids(tree.folders[1].threads)).toEqual(["f1old", "f1new"]);
    expect(ids(tree.threads)).toEqual(["topOld", "topNew"]);
  });
});

describe("arrangeThreads", () => {
  it("keeps pinned threads on top in their place, above live unpinned ones", () => {
    const agents = build([
      spawn("pinnedOld", 1),
      spawn("pinnedNew", 2),
      spawn("plain", 3),
      spawn("live", 4),
      ["pinnedOld", 5, { type: "pinned", pinned: true }],
      ["pinnedNew", 5, { type: "pinned", pinned: true }],
      status("live", 6, "working"),
      status("pinnedOld", 6, "working"),
    ]);
    const { pinned, tree } = arrangeThreads(Object.values(agents), [], "newest", agents, 7);
    expect(ids(pinned)).toEqual(["pinnedNew", "pinnedOld"]);
    expect(ids(tree.threads)).toEqual(["live", "plain"]);
  });
});

describe("nextGraceEnd", () => {
  it("is the earliest end of a grace period still running", () => {
    const agents = build([
      spawn("a", 0),
      spawn("b", 0),
      spawn("busy", 0),
      spawn("old", 0),
      status("old", 1, "working"),
      status("old", 2, "idle"),
      status("a", 20_000, "working"),
      status("a", 30_000, "idle"),
      status("b", 20_000, "working"),
      status("b", 25_000, "done"),
      status("busy", 20_000, "working"),
    ]);
    const threads = Object.values(agents);
    expect(nextGraceEnd(threads, agents, 26_000)).toBe(25_000 + LIVE_GRACE_MS);
    expect(nextGraceEnd(threads, agents, 25_000 + LIVE_GRACE_MS)).toBe(30_000 + LIVE_GRACE_MS);
    expect(nextGraceEnd(threads, agents, 30_000 + LIVE_GRACE_MS)).toBeNull();
  });
});
