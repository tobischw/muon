import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "./agents";
import { layerPins, unpinnedBetween, withPin } from "./personal-pins";

function info(id: string, parentId: string | null = null): AgentInfo {
  return {
    id,
    parentId,
    rootId: parentId ?? id,
    projectId: "p_shop",
    kind: parentId ? "subagent" : "thread",
    title: id,
    color: 0,
    options: { model: "claude-opus-5-5", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

function agents(...events: [string, AgentEvent][]) {
  const envs: Envelope[] = events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i, event }));
  return applyEvents(initialAgentsState, envs).agents;
}

const threads = agents(
  ["t1", { type: "spawned", agent: info("t1") }],
  ["t2", { type: "spawned", agent: info("t2") }],
  ["s1", { type: "spawned", agent: info("s1", "t1") }],
);

describe("withPin", () => {
  it("pins and unpins one thread, and leaves the pins alone when that's so already", () => {
    const pinned = withPin({}, "t1", true);
    expect(pinned).toEqual({ t1: true });
    expect(withPin(pinned, "t1", true)).toBe(pinned);
    expect(withPin(pinned, "t1", false)).toEqual({});
    expect(unpinnedBetween(pinned, {})).toEqual(["t1"]);
  });
});

describe("layerPins", () => {
  it("shows the threads pinned here pinned, whatever their host says", () => {
    const layered = layerPins(threads, { t2: true });
    expect(layered.t2.pinned).toBe(true);
    expect(layered.t1.pinned).toBe(false);
    // The rest is untouched.
    expect(layered.t1).toBe(threads.t1);
  });

  it("unpins a thread just unpinned here", () => {
    const pinned = layerPins(threads, { t1: true });
    expect(layerPins(pinned, {}, ["t1"]).t1.pinned).toBe(false);
  });

  it("changes nothing when nothing needs changing", () => {
    const pinned = layerPins(threads, { t1: true });
    expect(layerPins(pinned, { t1: true })).toBe(pinned);
    expect(layerPins(threads, {}, ["t2"])).toBe(threads);
  });

  it("never pins a subagent or a thread it doesn't know", () => {
    expect(layerPins(threads, { s1: true, gone: true })).toBe(threads);
  });

  it("keeps a pin through the thread's later events", () => {
    const pinned = layerPins(threads, { t1: true });
    const state = applyEvents({ ...initialAgentsState, agents: pinned, lastSeq: 3 }, [
      { seq: 4, agentId: "t1", at: 4, event: { type: "status", status: "thinking", activity: null } },
    ]);
    expect(state.agents.t1.pinned).toBe(true);
  });
});
