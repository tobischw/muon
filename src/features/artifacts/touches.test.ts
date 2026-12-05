import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, ToolCall, ToolResult } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import { artifactPathsOf, lastArtifactTouch, threadAgents } from "./touches";

function info(id: string, parentId: string | null = null): AgentInfo {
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
    createdAt: 0,
  };
}

function call(id: string, title: string): ToolCall {
  return { id, name: "write_file", title, detail: null, childAgentId: null };
}

function result(callId: string, extra: Partial<ToolResult> = {}): ToolResult {
  return { callId, ok: true, summary: "", output: "", patch: null, images: [], ...extra };
}

function stream(...events: [string, AgentEvent][]): Envelope[] {
  return events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i, event }));
}

describe("artifactPathsOf", () => {
  it("collects artifact paths from the title, patch and images", () => {
    const r = result("c1", {
      patch: { path: "artifact:plan.md", before: "", after: "x" },
      images: ["artifact:shots/a.png", "docs/b.png"],
    });
    expect(artifactPathsOf(call("c1", "Write artifact:plan.md"), r)).toEqual(["artifact:plan.md", "artifact:shots/a.png"]);
  });

  it("ignores worktree paths", () => {
    expect(artifactPathsOf(call("c1", "Write src/a.ts"), null)).toEqual([]);
  });
});

describe("lastArtifactTouch", () => {
  const state = applyEvents(
    initialAgentsState,
    stream(
      ["t1", { type: "spawned", agent: info("t1") }],
      ["t1", { type: "toolStarted", call: call("c1", "Write artifact:plan.md") }],
      ["t1", { type: "toolFinished", result: result("c1") }],
      ["s1", { type: "spawned", agent: info("s1", "t1") }],
      ["s1", { type: "toolStarted", call: call("c2", "Write artifact:mockup.html") }],
      ["s1", { type: "toolFinished", result: result("c2") }],
      ["t1", { type: "toolStarted", call: call("c3", "Write artifact:plan.md") }],
      ["t2", { type: "spawned", agent: info("t2") }],
    ),
  );
  const thread = threadAgents(state.agents, "s1");

  it("finds the thread's agents from any of them", () => {
    expect(thread.map((a) => a.info.id).sort()).toEqual(["s1", "t1"]);
    expect(threadAgents(state.agents, "missing")).toEqual([]);
  });

  it("returns the latest finished call touching the path, across the thread", () => {
    expect(lastArtifactTouch(thread, "artifact:plan.md")).toBe(2);
    expect(lastArtifactTouch(thread, "artifact:mockup.html")).toBe(5);
    expect(lastArtifactTouch(thread)).toBe(5);
    expect(lastArtifactTouch(thread, "artifact:none.md")).toBe(0);
  });
});
