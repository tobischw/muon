import { describe, expect, it } from "vitest";
import type { AgentEvent, ModelInfo } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import { costUsd, pricingOf, toAgentSummary, toEventsLite, toProjectEventLite, toTranscript } from "./agent-summary";

const models = [
  { id: "anthropic:claude-x", pricing: { input: 3, output: 15, cacheRead: 0.3, cacheWrite: 3.75 } },
] as unknown as ModelInfo[];

const info = {
  id: "t1",
  parentId: null,
  rootId: "t1",
  projectId: "p1",
  kind: "thread",
  title: "Fix the build",
  color: 0,
  options: { model: "anthropic:claude-x", effort: "high", mode: "ask" },
  cwd: "/w",
  branch: "muon/fix-t1",
  forkedFrom: null,
  createdAt: 100,
} as const;

/** The first lite event for an engine event, or null when frames get none. */
const toEventLite = (...args: Parameters<typeof toEventsLite>) => toEventsLite(...args)[0] ?? null;

function agentAfter(events: object[]) {
  const envs = events.map((event, i) => ({ seq: i + 1, agentId: "t1", threadId: "t1", at: 100 + i, event }));
  return applyEvents(initialAgentsState, envs as never).agents.t1;
}

describe("agent summaries", () => {
  it("prices usage per million tokens", () => {
    const usage = { inputTokens: 1_000_000, outputTokens: 100_000, cacheReadTokens: 0, cacheWriteTokens: 0 };
    expect(costUsd(usage, models[0].pricing)).toBeCloseTo(4.5);
    expect(costUsd(usage, null)).toBe(0);
    expect(pricingOf(models, "claude-x")).toBe(models[0].pricing);
  });

  it("summarizes an agent with its cost", () => {
    const agent = agentAfter([
      { type: "spawned", agent: info },
      { type: "usage", usage: { inputTokens: 2_000_000, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0 } },
    ]);
    expect(toAgentSummary(agent, models, false)).toMatchObject({
      id: "t1",
      title: "Fix the build",
      projectId: "p1",
      costUsd: 6,
      branch: "muon/fix-t1",
      color: 0,
      archived: false,
      waiting: null,
    });
  });

  const permission = { id: "perm-1", tool: "bash", title: "Run pnpm deploy", detail: "pnpm deploy --prod", suggestedRule: null };
  const questions = { id: "ask-1", questions: [{ question: "Which database?", header: "Database", options: [{ label: "Postgres", description: null }], multiSelect: false }] };

  it("says what an agent waits for and gives the request id, but not what it asks without transcripts:read", () => {
    const asking = agentAfter([{ type: "spawned", agent: info }, { type: "permissionRequested", request: permission }]);
    const event = { type: "permissionRequested", request: permission } as const;
    expect(toEventLite(event, asking, models, false)).toEqual({ type: "waiting", agentId: "t1", requestId: "perm-1", kind: "permission", title: "Needs your permission" });
    expect(toAgentSummary(asking, models, false).waiting).toEqual({ requestId: "perm-1", kind: "permission", title: "Needs your permission" });
    expect(JSON.stringify(toAgentSummary(asking, models, false))).not.toContain("deploy");

    expect(toEventLite(event, asking, models, true)).toMatchObject({
      type: "waiting",
      requestId: "perm-1",
      permission: { tool: "bash", title: "Run pnpm deploy", detail: "pnpm deploy --prod" },
    });
  });

  it("gives questions' text only with transcripts:read", () => {
    const asking = agentAfter([{ type: "spawned", agent: info }, { type: "questionAsked", request: questions }]);
    const event = { type: "questionAsked", request: questions } as const;
    const plain = toEventLite(event, asking, models, false);
    expect(plain).toEqual({ type: "waiting", agentId: "t1", requestId: "ask-1", kind: "question", title: "Has a question" });
    expect(JSON.stringify(plain)).not.toContain("database");
    expect(toEventLite(event, asking, models, true)).toMatchObject({ requestId: "ask-1", questions: questions.questions });
    expect(toAgentSummary(asking, models, true).waiting).toMatchObject({ kind: "question", questions: questions.questions });
  });

  it("clears waiting once the prompt is answered", () => {
    const answered = agentAfter([
      { type: "spawned", agent: info },
      { type: "permissionRequested", request: permission },
      { type: "permissionResolved", requestId: "perm-1", decision: "allowOnce" },
    ]);
    expect(toEventLite({ type: "permissionResolved", requestId: "perm-1", decision: "allowOnce" }, answered, models, false)).toMatchObject({
      type: "status",
      agent: { waiting: null },
    });
  });

  it("tells frames when a thread is renamed or moves to Done", () => {
    const agent = agentAfter([
      { type: "spawned", agent: info },
      { type: "archived", archived: true, automatic: false },
    ]);
    expect(toEventLite({ type: "archived", archived: true, automatic: false }, agent, models, false)).toMatchObject({ type: "status", agent: { archived: true } });
    expect(toEventLite({ type: "retitled", title: "New", automatic: false }, agent, models, false)).toMatchObject({ type: "status" });
  });

  it("keeps message text and tool lines out of events without transcripts:read", () => {
    const agent = agentAfter([{ type: "spawned", agent: info }]);
    expect(toEventLite({ type: "textDelta", text: "secret" }, agent, models, false)).toBeNull();
    expect(toEventLite({ type: "textDelta", text: "hi" }, agent, models, true)).toEqual({ type: "text", agentId: "t1", text: "hi" });
    expect(toEventLite({ type: "status", status: "working", activity: null }, agent, models, false)).toMatchObject({ type: "status" });
  });

  it("gives a changed task list whole, so frames needn't read it again", () => {
    const agent = agentAfter([{ type: "spawned", agent: info }]);
    const tasks = [{ id: 1, title: "Write the test", detail: null, status: "pending" as const, note: null }];
    expect(toEventsLite({ type: "tasksChanged", tasks, by: "agent" } as AgentEvent, agent, models, false)).toEqual([{ type: "tasks", agentId: "t1", tasks }]);
  });

  it("tells frames about checkpoints and merge state", () => {
    const agent = agentAfter([{ type: "spawned", agent: info }]);
    expect(toEventsLite({ type: "checkpoint", turn: 2, sha: "abc" }, agent, models, false)).toEqual([{ type: "checkpoint", agentId: "t1", turn: 2 }]);
    const merge = { target: "main", head: "abc", ahead: 2, behind: 0, uncommitted: false };
    expect(toEventsLite({ type: "mergeChecked", state: merge }, agent, models, false)).toEqual([{ type: "merge", agentId: "t1", state: merge }]);
    expect(toEventsLite({ type: "mergeChecked", state: null }, agent, models, false)).toEqual([{ type: "merge", agentId: "t1", state: null }]);
  });

  it("says a file was edited, and which only with transcripts:read", () => {
    const edited = agentAfter([
      { type: "spawned", agent: info },
      { type: "toolStarted", call: { id: "c1", name: "edit_file", title: "Edit src/a.ts", detail: null, childAgentId: null } },
    ]);
    const finished: AgentEvent = {
      type: "toolFinished",
      result: { callId: "c1", ok: true, summary: "+1 −1", output: "", patch: { path: "src/a.ts", before: "a", after: "b" }, images: [] },
    };
    expect(toEventsLite(finished, edited, models, false)).toEqual([{ type: "fileEdited", agentId: "t1" }]);
    expect(toEventsLite(finished, edited, models, true)).toEqual([
      { type: "tool", agentId: "t1", name: "edit_file", title: "Edit src/a.ts", ok: true },
      { type: "fileEdited", agentId: "t1", path: "src/a.ts" },
    ]);
    expect(toEventsLite({ type: "fileEdited", path: "notes.md", sha: "x" }, edited, models, false)).toEqual([{ type: "fileEdited", agentId: "t1" }]);
    expect(toEventsLite({ type: "fileDiscarded", path: "notes.md" }, edited, models, true)).toEqual([{ type: "fileEdited", agentId: "t1", path: "notes.md" }]);
  });

  it("gives project events with only the project", () => {
    const projectOf = (id: string) => (id === "t1" ? "p1" : undefined);
    expect(toProjectEventLite({ type: "filesChanged", projectId: "p2", paths: ["secret.txt"] }, projectOf)).toEqual({ type: "filesChanged", projectId: "p2" });
    expect(toProjectEventLite({ type: "filesChanged", threadId: "t1" }, projectOf)).toEqual({ type: "filesChanged", projectId: "p1" });
    expect(toProjectEventLite({ type: "filesChanged", threadId: "gone" }, projectOf)).toBeNull();
    expect(toProjectEventLite({ type: "memoryChanged", projectId: "p1" }, projectOf)).toEqual({ type: "memoryChanged", projectId: "p1" });
    expect(toProjectEventLite({ type: "contextChanged", projectId: "p1" }, projectOf)).toEqual({ type: "contextChanged", projectId: "p1" });
    expect(toProjectEventLite({ type: "skillsChanged" }, projectOf)).toEqual({ type: "skillsChanged", projectId: null });
    expect(toProjectEventLite({ type: "extensionsChanged", generation: 2 }, projectOf)).toBeNull();
  });

  it("gives a plain transcript", () => {
    const agent = agentAfter([
      { type: "spawned", agent: info },
      { type: "userMessage", turn: 1, text: "go" },
      { type: "toolStarted", call: { id: "c1", name: "bash", title: "Run ls", detail: null, childAgentId: null } },
      { type: "toolFinished", result: { callId: "c1", ok: true, summary: "", output: "", patch: null, images: [] } },
    ]);
    expect(toTranscript(agent).map((i) => i.kind)).toEqual(["user", "tool"]);
    expect(toTranscript(agent)[1]).toMatchObject({ name: "bash", title: "Run ls", ok: true });
  });
});
