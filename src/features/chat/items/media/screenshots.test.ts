import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, ToolCall, ToolResult } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import {
  blankNote,
  formatTarget,
  parseSize,
  screenshotTarget,
  showsAsCard,
  threadScreenshots,
} from "./screenshots";

function info(id: string, parentId: string | null = null): AgentInfo {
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

const shot = (id: string, target: string): ToolCall => ({
  id,
  name: "screenshot",
  title: `Screenshot ${formatTarget(target)}`,
  detail: target,
  childAgentId: null,
});

function result(callId: string, images: string[], ok = true): ToolResult {
  return { callId, ok, summary: ok ? "1280×800" : "timed out", output: "", patch: null, images };
}

function stream(...events: [string, AgentEvent][]): Envelope[] {
  return events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i * 1000, event }));
}

describe("screenshot steps", () => {
  const agents = applyEvents(
    initialAgentsState,
    stream(
      ["t1", { type: "spawned", agent: info("t1") }],
      ["t1", { type: "toolStarted", call: shot("c1", "http://localhost:5173/") }],
      ["t1", { type: "toolFinished", result: result("c1", ["artifact:screenshots/home.png"]) }],
      ["s1", { type: "spawned", agent: info("s1", "t1") }],
      ["s1", { type: "toolStarted", call: shot("c2", "http://localhost:5173/settings") }],
      ["t1", { type: "toolStarted", call: { ...shot("c3", "x"), name: "bash" } }],
      ["s1", { type: "toolFinished", result: result("c2", ["artifact:screenshots/settings.png"]) }],
      ["t1", { type: "toolStarted", call: shot("c4", "http://localhost:5173/broken") }],
      ["t1", { type: "toolFinished", result: result("c4", [], false) }],
      ["t1", { type: "toolStarted", call: shot("c5", "artifact:mockup.html") }],
    ),
  ).agents;

  it("collects a thread's screenshots in event order across agents", () => {
    const shots = threadScreenshots([agents.s1, agents.t1]);
    expect(shots.map((s) => [s.agentId, s.callId, s.path, s.size])).toEqual([
      ["t1", "c1", "artifact:screenshots/home.png", "1280×800"],
      ["s1", "c2", "artifact:screenshots/settings.png", "1280×800"],
    ]);
    expect(shots[0]).toMatchObject({ target: "http://localhost:5173/", at: 2000 });
  });

  it("shows running and successful steps as cards, failures as rows", () => {
    expect(showsAsCard(shot("a", "u"), null)).toBe(true);
    expect(showsAsCard(shot("a", "u"), result("a", ["artifact:a.png"]))).toBe(true);
    expect(showsAsCard(shot("a", "u"), result("a", [], false))).toBe(false);
    expect(showsAsCard(shot("a", "u"), result("a", []))).toBe(false);
    expect(showsAsCard({ ...shot("a", "u"), name: "bash" }, null)).toBe(false);
  });

  it("reads the target from the detail, else the title", () => {
    expect(screenshotTarget(shot("a", "http://localhost:5173/a"))).toBe("http://localhost:5173/a");
    expect(screenshotTarget({ ...shot("a", ""), detail: null, title: "Screenshot localhost:5173/a" })).toBe("localhost:5173/a");
  });
});

describe("formatTarget", () => {
  it("shortens URLs to host and path", () => {
    expect(formatTarget("http://localhost:5173/")).toBe("localhost:5173");
    expect(formatTarget("http://localhost:5173/settings")).toBe("localhost:5173/settings");
    expect(formatTarget("https://example.com/a?b=1#/c")).toBe("example.com/a?b=1#/c");
    expect(formatTarget("file:///Users/me/a%20b.html")).toBe("/Users/me/a b.html");
  });

  it("labels artifacts and keeps worktree paths", () => {
    expect(formatTarget("artifact:mockup.html")).toBe("mockup.html");
    expect(formatTarget("public/index.html")).toBe("public/index.html");
  });
});

describe("parseSize", () => {
  it("reads dimensions from a summary", () => {
    expect(parseSize("1280×800")).toEqual({ width: 1280, height: 800 });
    expect(parseSize("390 x 844 @2x")).toEqual({ width: 390, height: 844 });
    expect(parseSize("saved")).toBeNull();
    expect(parseSize("0×800")).toBeNull();
  });
});

describe("blankNote", () => {
  it("reads the note of a blank capture", () => {
    const note = "The page rendered blank: nothing had drawn after 9 s (the image is all #ffffff).";
    const blank = { ...result("c1", ["artifact:screenshots/x.png"]), summary: "1280×800 · blank" };
    expect(blankNote({ ...blank, output: `${note}\nSaved artifact:screenshots/x.png` })).toBe(note);
    expect(blankNote({ ...blank, output: "" })).toBe("The page rendered blank.");
    expect(parseSize(blank.summary)).toEqual({ width: 1280, height: 800 });
    expect(blankNote(result("c1", ["artifact:screenshots/x.png"]))).toBeNull();
  });
});
