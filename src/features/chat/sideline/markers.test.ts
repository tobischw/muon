import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentState } from "@/store/agents";
import { completedAt } from "@/features/tasks/tasks";
import { deriveMarkers, type ChildSummary, type MarkerContext } from "./markers";

function info(id: string, parentId: string | null, color = 0): AgentInfo {
  return {
    id,
    parentId,
    rootId: "t1",
    projectId: "p1",
    kind: parentId ? "subagent" : "thread",
    title: id,
    color,
    options: { model: "m", effort: "high", mode: "ask" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

const tool = (id: string, title: string, child: string | null = null): AgentEvent => ({
  type: "toolStarted",
  call: { id, name: "some_tool", title, detail: "detail", childAgentId: child },
});
const finished = (id: string, ok: boolean, summary: string): AgentEvent => ({
  type: "toolFinished",
  result: { callId: id, ok, summary, output: "", patch: null, images: [] },
});
const request = { id: "r1", tool: "bash", title: "Run pnpm test", detail: null, suggestedRule: null };

function run(events: [string, AgentEvent][]): Record<string, AgentState> {
  const envs = events.map(([agentId, event], i): Envelope => ({ seq: i + 1, agentId, at: i * 1000, event }));
  return applyEvents(initialAgentsState, envs).agents;
}

function contextOf(agents: Record<string, AgentState>, id: string): MarkerContext {
  const agent = agents[id];
  return {
    active: ["thinking", "working", "waiting"].includes(agent.status),
    pendingPermissionId: agent.pendingPermission?.id ?? null,
    child: (childId): ChildSummary | undefined => {
      const child = agents[childId];
      return child && { title: child.info.title, color: child.info.color, status: child.status };
    },
  };
}

const base: [string, AgentEvent][] = [
  ["t1", { type: "spawned", agent: info("t1", null) }],
  ["t1", { type: "status", status: "working", activity: null }],
  ["t1", { type: "userMessage", turn: 1, text: "Fix the bug\nwith detail" }],
  ["t1", { type: "textDelta", text: "Looking." }],
  ["t1", tool("c1", "Read a.ts")],
  ["t1", finished("c1", true, "40 lines")],
  ["t1", tool("c2", "Run tests")],
  ["t1", finished("c2", false, "2 failed")],
  ["t1", { type: "thinkingDelta", text: "hm" }],
  ["t1", { type: "notice", message: "fyi" }],
];

describe("deriveMarkers", () => {
  it("marks turns and tool calls in transcript order, skipping prose and notices", () => {
    const agents = run(base);
    const markers = deriveMarkers(agents.t1.transcript, contextOf(agents, "t1"));
    expect(markers.map((m) => [m.kind, m.title, m.tone, m.turn])).toEqual([
      ["turn", "Fix the bug", "neutral", 1],
      ["tool", "Read a.ts", "neutral", null],
      ["tool", "Run tests", "failed", null],
    ]);
    expect(markers[1]).toMatchObject({ detail: "40 lines", durationMs: 1000 });
  });

  it("names a command by what it's for", () => {
    const command = (id: string, line: string, description?: string): AgentEvent => ({
      type: "toolStarted",
      call: { id, name: "bash", title: `Run ${line}`, detail: line, childAgentId: null, description },
    });
    const agents = run([...base, ["t1", command("c3", "git status --short; git log -3", "Check repo status")], ["t1", command("c4", "pnpm test")]]);
    const titles = deriveMarkers(agents.t1.transcript, contextOf(agents, "t1")).map((m) => m.title);
    expect(titles.slice(-2)).toEqual(["Check repo status", "Run tests"]);
  });

  it("shows unanswered tool calls running only while the agent is active", () => {
    const agents = run([...base, ["t1", tool("c3", "Build")]]);
    const ctx = contextOf(agents, "t1");
    expect(deriveMarkers(agents.t1.transcript, ctx).at(-1)).toMatchObject({ tone: "running", detail: "detail", durationMs: null });
    expect(deriveMarkers(agents.t1.transcript, { ...ctx, active: false }).at(-1)).toMatchObject({ tone: "neutral" });
  });

  it("colors subagent calls by their agent and follows its status", () => {
    const events: [string, AgentEvent][] = [
      ...base,
      ["t1", tool("c3", "Explore", "s1")],
      ["s1", { type: "spawned", agent: info("s1", "t1", 5) }],
      ["s1", { type: "status", status: "working", activity: null }],
    ];
    let agents = run(events);
    expect(deriveMarkers(agents.t1.transcript, contextOf(agents, "t1")).at(-1)).toMatchObject({
      kind: "subagent",
      title: "s1",
      tone: "running",
      childId: "s1",
      color: 5,
    });

    agents = run([...events, ["s1", { type: "finished", outcome: { kind: "done", summary: "ok" } }]]);
    expect(deriveMarkers(agents.t1.transcript, contextOf(agents, "t1")).at(-1)).toMatchObject({ tone: "done" });
  });

  it("falls back to the call title before the subagent exists", () => {
    const agents = run([...base, ["t1", tool("c3", "Explore", "s9")]]);
    expect(deriveMarkers(agents.t1.transcript, contextOf(agents, "t1")).at(-1)).toMatchObject({
      title: "Explore",
      tone: "neutral",
      childId: "s9",
      color: null,
    });
  });

  it("marks permission requests amber while waiting and neutral once answered", () => {
    const asked: [string, AgentEvent][] = [...base, ["t1", { type: "permissionRequested", request }]];
    let agents = run(asked);
    expect(deriveMarkers(agents.t1.transcript, contextOf(agents, "t1")).at(-1)).toMatchObject({
      kind: "permission",
      tone: "waiting",
      detail: "Waiting for you",
    });

    agents = run([...asked, ["t1", { type: "permissionResolved", requestId: "r1", decision: "deny" }]]);
    expect(deriveMarkers(agents.t1.transcript, contextOf(agents, "t1")).at(-1)).toMatchObject({ tone: "neutral", detail: "Denied" });
  });

  it("marks questions in place of their ask_user call, amber while waiting", () => {
    const question = { question: "Which database?", header: "Database", options: [], multiSelect: false };
    const asked: [string, AgentEvent][] = [
      ...base,
      ["t1", { type: "toolStarted", call: { id: "c3", name: "ask_user", title: "Ask: Which database?", detail: null, childAgentId: null } }],
      ["t1", { type: "questionAsked", request: { id: "q1", questions: [question] } }],
      ["t1", { type: "status", status: "waiting", activity: "Asks: Which database?" }],
    ];
    let agents = run(asked);
    let markers = deriveMarkers(agents.t1.transcript, contextOf(agents, "t1"));
    expect(markers.filter((m) => m.title.includes("database"))).toHaveLength(1);
    expect(markers.at(-1)).toMatchObject({ kind: "question", title: "Which database?", tone: "waiting", detail: "Waiting for you" });

    const answers = [{ question: "Which database?", selected: ["Postgres (recommended)"], other: "with pgvector" }];
    agents = run([...asked, ["t1", { type: "questionAnswered", requestId: "q1", answers }]]);
    markers = deriveMarkers(agents.t1.transcript, contextOf(agents, "t1"));
    expect(markers.at(-1)).toMatchObject({ tone: "neutral", detail: "Postgres, with pgvector" });
  });

  it("marks checkpoints, compactions, turn ends and outcomes", () => {
    const agents = run([
      ...base,
      ["t1", { type: "compacted", summary: "Kept the plan\nand more" }],
      ["t1", { type: "status", status: "idle", activity: null }],
      ["t1", { type: "checkpoint", turn: 1, sha: "abcdef123456" }],
      ["t1", { type: "finished", outcome: { kind: "failed", error: "boom" } }],
    ]);
    const markers = deriveMarkers(agents.t1.transcript, contextOf(agents, "t1")).slice(3);
    expect(markers.map((m) => [m.kind, m.title, m.detail, m.tone])).toEqual([
      ["compaction", "Context compacted", "Kept the plan", "neutral"],
      ["end", "Turn 1 done", null, "done"],
      ["checkpoint", "Checkpoint 1", "abcdef1", "neutral"],
      ["end", "Failed", "boom", "failed"],
    ]);
    expect(markers[1].durationMs).toBe(10_000);
  });

  it("titles compactions with why and what they saved", () => {
    const agents = run([
      ...base,
      ["t1", { type: "compacted", summary: null, reason: "idle", clearedOutputs: 14, savedTokens: 38_000 }],
      ["t1", { type: "compacted", summary: "Kept the plan", reason: "threshold" }],
    ]);
    const markers = deriveMarkers(agents.t1.transcript, contextOf(agents, "t1")).slice(3);
    expect(markers.map((m) => [m.title, m.detail])).toEqual([
      ["Cleared 14 old tool outputs · saved ~38k tokens", null],
      ["Compacted at the limit", "Kept the plan"],
    ]);
  });

  it("marks screenshot steps with their image once saved", () => {
    const shot: AgentEvent = {
      type: "toolStarted",
      call: { id: "c9", name: "screenshot", title: "Screenshot localhost:5173", detail: "http://localhost:5173/", childAgentId: null },
    };
    let agents = run([...base, ["t1", shot]]);
    expect(deriveMarkers(agents.t1.transcript, contextOf(agents, "t1")).at(-1)).toMatchObject({
      kind: "screenshot",
      tone: "running",
      detail: "http://localhost:5173/",
      image: null,
    });

    agents = run([
      ...base,
      ["t1", shot],
      ["t1", { type: "toolFinished", result: { callId: "c9", ok: true, summary: "1280×800", output: "", patch: null, images: ["artifact:screenshots/home.png"] } }],
    ]);
    expect(deriveMarkers(agents.t1.transcript, contextOf(agents, "t1")).at(-1)).toMatchObject({
      kind: "screenshot",
      tone: "neutral",
      detail: "1280×800",
      image: "artifact:screenshots/home.png",
    });
  });

  it("marks inline widgets, amber while waiting, but not pinned ones", () => {
    const widget = (id: string, pinned: boolean, waiting: boolean): AgentEvent => ({
      type: "widgetShown",
      widget: { id, title: id === "w1" ? "Deploy" : null, pinned, waiting, body: [], version: 1 },
    });
    const shown = run([...base, ["t1", widget("w1", false, true)], ["t1", widget("w2", true, false)]]);
    expect(deriveMarkers(shown.t1.transcript, contextOf(shown, "t1")).filter((m) => m.kind === "widget")).toMatchObject([
      { title: "Deploy", tone: "waiting", detail: "Waiting for you" },
    ]);
    const sent = run([...base, ["t1", widget("w1", false, true)], ["t1", { type: "widgetSubmitted", widgetId: "w1", values: {} }]]);
    expect(deriveMarkers(sent.t1.transcript, contextOf(sent, "t1")).at(-1)).toMatchObject({ kind: "widget", tone: "neutral", detail: "Sent" });
  });
});

describe("task markers", () => {
  it("marks the tasks call that finished a task, and leaves other task calls as ticks", () => {
    const tasksCall = (id: string): AgentEvent => ({
      type: "toolStarted",
      call: { id, name: "tasks", title: "Tasks", detail: null, childAgentId: null },
    });
    const task = (status: "pending" | "in_progress" | "done") => ({ id: 1, title: "Write tests", detail: null, status, note: null });
    const agents = run([
      ["t1", { type: "spawned", agent: info("t1", null) }],
      ["t1", tasksCall("c1")],
      ["t1", { type: "tasksChanged", tasks: [task("in_progress")], by: "agent" }],
      ["t1", tasksCall("c2")],
      ["t1", { type: "tasksChanged", tasks: [task("done")], by: "agent" }],
    ]);
    const agent = agents.t1;
    const markers = deriveMarkers(agent.transcript, { ...contextOf(agents, "t1"), completedTasks: completedAt(agent.tasks) });
    expect(markers.map((m) => [m.kind, m.title])).toEqual([
      ["tool", "Tasks"],
      ["task", "Write tests"],
    ]);
  });
});
