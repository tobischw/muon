import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, ProjectContext } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentState } from "@/store/agents";
import { buildCard, contextLine, contextProgress, SAVED_SHOWN_MS } from "./context-progress";

const info: AgentInfo = {
  id: "c1",
  parentId: null,
  rootId: "c1",
  projectId: "p1",
  kind: "context",
  title: "Project context",
  color: 0,
  options: { model: "m", effort: "medium", mode: "ask" },
  cwd: "/work/app",
  branch: null,
  forkedFrom: null,
  createdAt: 0,
};

let callId = 0;
/** A finished tool call: started then finished. */
function call(name: string, title: string, summary = "ok", ok = true): AgentEvent[] {
  const id = `call${++callId}`;
  return [
    { type: "toolStarted", call: { id, name, title, detail: null, childAgentId: null } },
    { type: "toolFinished", result: { callId: id, ok, summary, output: "", patch: null, images: [] } },
  ];
}
const started = (name: string, title: string): AgentEvent => ({
  type: "toolStarted",
  call: { id: `call${++callId}`, name, title, detail: null, childAgentId: null },
});
const status = (s: "working" | "idle" | "failed" | "cancelled", activity: string | null = null): AgentEvent => ({
  type: "status",
  status: s,
  activity,
});
const text = (t: string): AgentEvent => ({ type: "textDelta", text: t });

/** Folds events into the context agent; event i happens at time i * 1000. */
function agentAfter(events: AgentEvent[]): AgentState {
  const all: AgentEvent[] = [
    { type: "spawned", agent: info },
    status("working"),
    { type: "userMessage", turn: 1, text: "Build the context document for this project." },
    ...events,
  ];
  const envs = all.map((event, i): Envelope => ({ seq: i + 1, agentId: "c1", at: i * 1000, event }));
  return applyEvents(initialAgentsState, envs).agents.c1;
}

const exploring = [
  ...call("read_file", "Read README.md", "40 lines"),
  ...call("read_file", "Read /work/app/src/main.rs", "120 lines"),
  ...call("read_file", "Read ./src/main.rs", "120 lines"),
  ...call("read_file", "Read src/lib/db.rs", "80 lines"),
  ...call("read_file", "Read missing.txt", "Cannot read", false),
  ...call("glob", "Find src/lib/**/*.rs", "4 files"),
  ...call("glob", "Find **/*.toml", "2 files"),
  ...call("grep", "Search TODO", "3 matches in 2 files"),
];

describe("contextProgress", () => {
  it("counts distinct files read, searches and folders while exploring", () => {
    const progress = contextProgress(agentAfter(exploring));
    expect(progress.phase).toBe("exploring");
    expect(progress.filesRead).toBe(3);
    expect(progress.searches).toBe(3);
    // ".", "src", "src/lib" (from a read and the glob's fixed prefix).
    expect(progress.folders).toBe(3);
    expect(progress.error).toBeNull();
  });

  it("keeps the last steps, oldest first, with the running one unresolved", () => {
    const progress = contextProgress(agentAfter([...exploring, started("read_file", "Read Cargo.toml")]), 3);
    expect(progress.steps.map((s) => s.target)).toEqual(["**/*.toml", "TODO", "Cargo.toml"]);
    expect(progress.steps[1]).toMatchObject({ tool: "grep", summary: "3 matches in 2 files", ok: true });
    expect(progress.steps[2]).toMatchObject({ summary: null, ok: null });
  });

  it("stays exploring through a short note between tool calls", () => {
    const progress = contextProgress(agentAfter([text("Let me look at the layout."), ...exploring]));
    expect(progress.phase).toBe("exploring");
    expect(contextProgress(agentAfter([...exploring, text("Next, the tests.")])).phase).toBe("exploring");
  });

  it("is writing once the reply after the last tool call reads like the document", () => {
    const progress = contextProgress(agentAfter([...exploring, text("# App\n\n## What"), text(" this is\n")]));
    expect(progress.phase).toBe("writing");
    expect(progress.draft).toBe("# App\n\n## What this is\n");
    expect(contextLine(progress)).toBe("Writing · 3 files");
  });

  it("is saved once the agent goes idle after its turn", () => {
    const progress = contextProgress(agentAfter([...exploring, text("# App\n"), status("idle")]));
    expect(progress.phase).toBe("saved");
    expect(contextLine(progress)).toBe("Saved · 3 files");
  });

  it("reports failures and stops", () => {
    const failed = contextProgress(agentAfter([...exploring, status("failed", "rate limited")]));
    expect(failed).toMatchObject({ phase: "failed", error: "rate limited" });
    expect(contextLine(failed)).toBe("rate limited");
    expect(contextProgress(agentAfter([status("cancelled", "Stopped")])).phase).toBe("stopped");
  });

  it("describes an agent that has only just started", () => {
    expect(contextLine(contextProgress(agentAfter([])))).toBe("Exploring");
    expect(contextLine(contextProgress(agentAfter(call("read_file", "Read a.md"))))).toBe("Exploring · 1 file");
  });
});

describe("buildCard", () => {
  const doc = (agentId: string | null, updatedAt: number): ProjectContext => ({ text: "# App", updatedAt, agentId, baseSha: null, reason: null });

  it("shows progress while the agent runs", () => {
    const agent = agentAfter(exploring);
    expect(buildCard(agent, "exploring", null, 0)).toBe("building");
  });

  it("shows the success state briefly, once the refetched document is the agent's", () => {
    const agent = agentAfter([...exploring, text("# App\n"), status("idle")]);
    const endedAt = agent.endedAt!;
    expect(buildCard(agent, "saved", doc("c0", 0), endedAt + 100)).toBe("building");
    expect(buildCard(agent, "saved", doc("c1", endedAt), endedAt + 100)).toBe("saved");
    expect(buildCard(agent, "saved", doc("c1", endedAt), endedAt + SAVED_SHOWN_MS)).toBeNull();
  });

  it("keeps a failure up until a newer document replaces it", () => {
    const agent = agentAfter([...exploring, status("failed", "boom")]);
    const endedAt = agent.endedAt!;
    expect(buildCard(agent, "failed", null, endedAt + 60_000)).toBe("ended");
    expect(buildCard(agent, "failed", doc("c0", endedAt - 1), endedAt)).toBe("ended");
    expect(buildCard(agent, "failed", doc(null, endedAt + 1), endedAt + 2)).toBeNull();
  });
});
