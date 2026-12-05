import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState, selectTree } from "@/store/agents";
import { cacheShare, recentSteps, reportOf, runEnd, spawnItemKey, subagentRun, treeStats } from "./steps";

function info(id: string, parentId: string | null): AgentInfo {
  return {
    id,
    parentId,
    rootId: "t1",
    projectId: "p1",
    kind: parentId ? "subagent" : "thread",
    title: id,
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

const tool = (id: string, title: string, child: string | null = null): AgentEvent => ({
  type: "toolStarted",
  call: { id, name: "read_file", title, detail: null, childAgentId: child },
});
const done = (id: string, summary: string): AgentEvent => ({
  type: "toolFinished",
  result: { callId: id, ok: true, summary, output: "", patch: null, images: [] },
});

const events: [string, number, AgentEvent][] = [
  ["t1", 0, { type: "spawned", agent: info("t1", null) }],
  ["t1", 0, { type: "status", status: "working", activity: null }],
  ["t1", 1, tool("a", "Read a")],
  ["t1", 2, done("a", "10 lines")],
  ["t1", 3, tool("b", "Explore", "s1")],
  ["s1", 3, { type: "spawned", agent: info("s1", "t1") }],
  ["s1", 3, { type: "status", status: "working", activity: null }],
  ["s1", 4, tool("c", "Read b")],
  ["s1", 5, done("c", "3 lines")],
  ["s1", 6, tool("d", "Read c")],
  ["s1", 7, done("d", "4 lines")],
  ["s1", 8, { type: "usage", usage: { inputTokens: 100, outputTokens: 20, cacheReadTokens: 0, cacheWriteTokens: 0 } }],
  ["s1", 9, { type: "finished", outcome: { kind: "done", summary: "Found it in b.ts" } }],
];

describe("agent summaries", () => {
  const state = applyEvents(
    initialAgentsState,
    events.map(([agentId, at, event], i): Envelope => ({ seq: i + 1, agentId, at, event })),
  );
  const s1 = state.agents.s1;

  it("lists the most recent finished steps, oldest first", () => {
    expect(recentSteps(s1, 2).map((s) => s.title)).toEqual(["Read b", "Read c"]);
    expect(recentSteps(state.agents.t1, 3).map((s) => s.title)).toEqual(["Read a"]);
  });

  it("reports a finished agent's summary and where it was started", () => {
    expect(reportOf(s1)).toBe("Found it in b.ts");
    expect(spawnItemKey(state.agents.t1, "s1")).toBe("5");
  });

  it("totals a thread's tree", () => {
    expect(treeStats(selectTree(state.agents, "t1"), 10)).toEqual({ agents: 2, running: 1, toolCalls: 4, activeMs: 10, tokens: 120 });
  });
});

describe("resumed subagents", () => {
  const resumed: [string, number, AgentEvent][] = [
    ...events,
    ["t1", 10, tool("e", "Resume", "s1")],
    ["s1", 10, { type: "userMessage", turn: 2, text: "Now fix it" }],
    ["s1", 10, { type: "status", status: "working", activity: null }],
  ];
  const state = applyEvents(
    initialAgentsState,
    resumed.map(([agentId, at, event], i): Envelope => ({ seq: i + 1, agentId, at, event })),
  );
  const s1 = state.agents.s1;

  it("numbers the parent's calls to a subagent", () => {
    expect(subagentRun(state.agents.t1, "s1", "5")).toBe(1);
    expect(subagentRun(state.agents.t1, "s1", "14")).toBe(2);
  });

  it("keeps how an earlier run ended while the subagent runs again", () => {
    expect(runEnd(s1, 1)).toEqual({ outcome: { kind: "done", summary: "Found it in b.ts" }, report: "Found it in b.ts", superseded: true });
    expect(runEnd(s1, 2)).toBeNull();
  });
});

describe("cacheShare", () => {
  const usage = (inputTokens: number, cacheReadTokens: number, cacheWriteTokens: number) =>
    ({ agent: { usage: { inputTokens, outputTokens: 0, cacheReadTokens, cacheWriteTokens } }, depth: 0 }) as unknown as Parameters<typeof cacheShare>[0][number];

  it("is the share of prompt tokens read from the cache", () => {
    expect(cacheShare([usage(10, 900, 90)])).toBeCloseTo(0.9);
    expect(cacheShare([usage(10, 900, 90), usage(0, 0, 0)])).toBeCloseTo(0.9);
  });

  it("is null before anything was sent", () => {
    expect(cacheShare([usage(0, 0, 0)])).toBeNull();
  });
});
