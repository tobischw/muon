import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, AgentKind, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import { latestScreenshots, recentThreadIds } from "./recent-screenshots";

function info(id: string, kind: AgentKind = "thread", projectId = "p1", parentId: string | null = null): AgentInfo {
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

function stream(...events: [string, AgentEvent][]): Envelope[] {
  return events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i * 1000, event }));
}

describe("recentThreadIds", () => {
  const agents = applyEvents(
    initialAgentsState,
    stream(
      ["old", { type: "spawned", agent: info("old") }],
      ["new", { type: "spawned", agent: info("new") }],
      ["live", { type: "spawned", agent: info("live") }],
      ["live", { type: "status", status: "working", activity: null }],
      ["old", { type: "status", status: "working", activity: null }],
      ["old", { type: "status", status: "idle", activity: null }],
      ["sub", { type: "spawned", agent: info("sub", "subagent", "p1", "new") }],
      ["ctx", { type: "spawned", agent: info("ctx", "context") }],
      ["other", { type: "spawned", agent: info("other", "thread", "p2") }],
    ),
  ).agents;

  it("orders the project's threads by last activity, running first", () => {
    expect(recentThreadIds(agents, "p1", 5)).toEqual(["live", "old", "new"]);
    expect(recentThreadIds(agents, "p1", 2)).toEqual(["live", "old"]);
  });
});

describe("latestScreenshots", () => {
  const file = (path: string, modifiedAt: number) => ({ path: `artifact:${path}`, bytes: 1, modifiedAt });

  it("merges threads' screenshots, newest first, skipping other artifacts", () => {
    const shots = latestScreenshots(
      [
        { agentId: "a", files: [file("screenshots/a1.png", 1), file("plan.md", 9), file("screenshots/a3.png", 3)] },
        { agentId: "b", files: [file("screenshots/b2.png", 2), file("logo.png", 8)] },
      ],
      2,
    );
    expect(shots.map((s) => [s.agentId, s.file.path])).toEqual([
      ["a", "artifact:screenshots/a3.png"],
      ["b", "artifact:screenshots/b2.png"],
    ]);
  });
});
