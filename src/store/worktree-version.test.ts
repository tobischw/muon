import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo } from "@/lib/protocol";
import { applyEvent, initialAgentsState, selectTree, selectWorktreeVersion, type AgentsState } from "./agents";

function info(id: string, parentId: string | null = null): AgentInfo {
  return {
    id,
    parentId,
    rootId: "t1",
    projectId: "p1",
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

/** What the version counts, recomputed from scratch. */
function scan(state: AgentsState, rootId: string): number {
  return selectTree(state.agents, rootId)
    .flatMap(({ agent }) => agent.transcript)
    .filter((item) => (item.kind === "tool" && item.result) || item.kind === "checkpoint" || item.kind === "discarded").length;
}

const call = (id: string) => ({ id, name: "write_file", title: "Write a.ts", detail: null, childAgentId: null });
const result = (callId: string) => ({ callId, ok: true, summary: "ok", output: "", patch: null, images: [] });

describe("selectWorktreeVersion", () => {
  it("stays equal to a full scan as the reducer appends and replaces items", () => {
    const steps: [string, AgentEvent][] = [
      ["t1", { type: "spawned", agent: info("t1") }],
      ["s1", { type: "spawned", agent: info("s1", "t1") }],
      ["t1", { type: "textDelta", text: "Let me" }],
      ["t1", { type: "toolStarted", call: call("c1") }],
      ["s1", { type: "toolStarted", call: call("c2") }],
      ["t1", { type: "toolFinished", result: result("c1") }],
      ["t1", { type: "textDelta", text: "Done" }],
      ["t1", { type: "textDelta", text: "." }],
      ["s1", { type: "toolFinished", result: result("c2") }],
      ["t1", { type: "checkpoint", turn: 1, sha: "abc" }],
      ["t1", { type: "fileDiscarded", path: "a.ts" }],
      ["t1", { type: "thinkingDelta", text: "Hmm" }],
    ];
    let state = initialAgentsState;
    const versions: number[] = [];
    steps.forEach(([agentId, event], i) => {
      state = applyEvent(state, { seq: i + 1, agentId, at: i, event });
      // Read every step, so each transcript's count is cached and then carried forward.
      versions.push(selectWorktreeVersion(state, "t1"));
      expect(versions.at(-1)).toBe(scan(state, "t1"));
    });
    expect(versions.at(-1)).toBe(4);
  });

  it("returns the cached count while the store is unchanged", () => {
    const state = applyEvent(initialAgentsState, { seq: 1, agentId: "t1", at: 0, event: { type: "spawned", agent: info("t1") } });
    expect(selectWorktreeVersion(state, "t1")).toBe(0);
    expect(selectWorktreeVersion(state, "t1")).toBe(0);
    expect(selectWorktreeVersion(state, "missing")).toBe(0);
  });
});
