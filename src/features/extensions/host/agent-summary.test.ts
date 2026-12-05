import { describe, expect, it } from "vitest";
import type { ModelInfo } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import { costUsd, pricingOf, toAgentSummary, toEventLite, toTranscript } from "./agent-summary";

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
    expect(toAgentSummary(agent, models)).toMatchObject({ id: "t1", title: "Fix the build", projectId: "p1", costUsd: 6, branch: "muon/fix-t1", color: 0, archived: false });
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
