import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, AgentKind, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentsState } from "@/store/agents";
import type { Viewer } from "@/features/multiplayer/for-you";
import { threadIdsNeedingYou, threadIdsWaitingOnYou } from "./needs-you";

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
    expect(threadIdsNeedingYou(state, "p1", null)).toEqual(["a"]);
  });

  it("brings up the thread of a waiting subagent, once even when several wait", () => {
    const state = build([spawn("t"), spawn("s1", "subagent", "t"), spawn("s2", "subagent", "t"), waiting("s1"), waiting("s2")]);
    expect(threadIdsNeedingYou(state, "p1", null)).toEqual(["t"]);
  });

  it("only counts the project in front", () => {
    const state = build([spawn("a"), spawn("x", "thread", undefined, "p2"), waiting("a"), waiting("x")]);
    expect(threadIdsNeedingYou(state, "p1", null)).toEqual(["a"]);
  });

  it("leaves out what waits on someone else in a shared project", () => {
    const asks = (id: string, to: string[]): [string, AgentEvent] => [id, { type: "questionAsked", request: { id: `q-${id}`, questions: [], to } }];
    const state = build([spawn("a"), spawn("b"), asks("a", ["m_ana"]), asks("b", ["m_sam"]), waiting("a"), waiting("b")]);
    const ana: Viewer = { you: "m_ana", role: "collaborator", project: undefined };
    expect(threadIdsNeedingYou(state, "p1", ana)).toEqual(["a"]);
  });
});

describe("threadIdsWaitingOnYou", () => {
  it("gathers every project's, each by who you are there", () => {
    const state = build([spawn("a"), spawn("x", "thread", undefined, "p2"), waiting("a"), waiting("x")]);
    const viewer = (projectId: string): Viewer | null => (projectId === "p2" ? { you: "m_ana", role: "viewer", project: undefined } : null);
    expect(threadIdsWaitingOnYou(state, viewer)).toEqual(["a"]);
  });
});
