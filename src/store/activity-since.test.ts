import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "./agents";

const info: AgentInfo = {
  id: "t",
  parentId: null,
  rootId: "t",
  projectId: "p",
  kind: "thread",
  title: "t",
  color: 0,
  options: { model: "m", effort: "high", mode: "autoEdit" },
  cwd: "/tmp",
  branch: null,
  forkedFrom: null,
  createdAt: 0,
};

function at(events: [number, AgentEvent][]) {
  const all: [number, AgentEvent][] = [[0, { type: "spawned", agent: info }], ...events];
  const envs: Envelope[] = all.map(([time, event], i) => ({ seq: i + 1, agentId: "t", at: time, event }));
  return applyEvents(initialAgentsState, envs).agents.t;
}

describe("activitySince", () => {
  it("starts again when the status or the activity changes, not on repeats", () => {
    const agent = at([
      [1_000, { type: "status", status: "working", activity: "Running tests" }],
      [5_000, { type: "status", status: "working", activity: "Running tests" }],
      [9_000, { type: "status", status: "thinking", activity: null }],
    ]);
    expect(agent.activitySince).toBe(9_000);
    // The turn's own clock keeps counting from its start.
    expect(agent.activeSince).toBe(1_000);
  });
});
