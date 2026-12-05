import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, AgentKind, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentsState } from "@/store/agents";
import { threadIdsNeedingYou } from "./needs-you";

function info(id: string, kind: AgentKind = "thread", parentId: string | null = null, projectId = "p1"): AgentInfo {
  return {
    id,
    parentId,
    rootId: parentId ?? id,
    projectId,
    kind,
    title: id,
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

function build(events: [string, AgentEvent][]): AgentsState {
  const envs: Envelope[] = events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i, event }));
  return applyEvents(initialAgentsState, envs);
}

const spawn = (id: string, kind?: AgentKind, parentId?: string, projectId?: string): [string, AgentEvent] => [
  id,
  { type: "spawned", agent: info(id, kind, parentId ?? null, projectId) },
];
const waiting = (id: string): [string, AgentEvent] => [id, { type: "status", status: "waiting", activity: null }];

describe("threadIdsNeedingYou", () => {
  it("lists a waiting thread once", () => {
    const state = build([spawn("a"), spawn("b"), waiting("a")]);
    expect(threadIdsNeedingYou(state, "p1")).toEqual(["a"]);
  });

  it("brings up the thread of a waiting subagent, once even when several wait", () => {
    const state = build([spawn("t"), spawn("s1", "subagent", "t"), spawn("s2", "subagent", "t"), waiting("s1"), waiting("s2")]);
    expect(threadIdsNeedingYou(state, "p1")).toEqual(["t"]);
  });

  it("only counts the project in front", () => {
    const state = build([spawn("a"), spawn("x", "thread", undefined, "p2"), waiting("a"), waiting("x")]);
    expect(threadIdsNeedingYou(state, "p1")).toEqual(["a"]);
  });
});
