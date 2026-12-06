import { describe, expect, it } from "vitest";
import type { AgentKind, AgentStatus, ModelInfo, ModelPricing, ToolCall, Usage } from "@/lib/protocol";
import type { AgentState, TranscriptItem } from "@/store/agents";
import { cardFigures, cardRows, cardSubtitle, formatCost } from "./thread-card";
import { threadStats } from "./thread-stats";

const OPUS = "anthropic:opus";
const HAIKU = "anthropic:haiku";
const MIN = 60_000;
const NOW = 1_000 * MIN;

const pricing = (input: number, output: number, cacheRead: number): ModelPricing => ({ input, output, cacheRead, cacheWrite: null });
const MODELS: ModelInfo[] = [model(OPUS, "Opus", pricing(10, 50, 1)), model(HAIKU, "Haiku", pricing(1, 5, 0.1))];

function model(id: string, label: string, price: ModelPricing | null): ModelInfo {
  return { id, label, provider: "Anthropic", providerId: "anthropic", note: "", available: true, contextWindow: 200_000, pricing: price };
}

const usage = (inputTokens: number, outputTokens: number, cacheReadTokens = 0): Usage => ({ inputTokens, outputTokens, cacheReadTokens, cacheWriteTokens: 0 });

let seq = 0;
const at = (minutesAgo: number) => NOW - minutesAgo * MIN;
const user = (text: string, ago: number): TranscriptItem => ({ kind: "user", turn: 1, text, attachments: [], key: String(seq++), at: at(ago) });
const reply = (ago: number): TranscriptItem => ({ kind: "text", text: "ok", key: String(seq++), at: at(ago) });
const checkpoint = (ago: number): TranscriptItem => ({ kind: "checkpoint", turn: 1, sha: "abc", key: String(seq++), at: at(ago) });

function tool(name: string, ok: boolean | null, ago: number, extra: Partial<ToolCall> = {}, patchPath?: string): TranscriptItem {
  const call: ToolCall = { id: `c${seq}`, name, title: name, detail: null, childAgentId: null, ...extra };
  const result =
    ok === null
      ? null
      : { callId: call.id, ok, summary: "", output: "", images: [], patch: patchPath ? { path: patchPath, before: "", after: "x" } : null };
  return { kind: "tool", call, result, finishedAt: result ? at(ago) : null, key: String(seq++), at: at(ago) };
}

interface Spec {
  id: string;
  kind?: AgentKind;
  model?: string;
  status?: AgentStatus;
  usage?: Usage;
  transcript?: TranscriptItem[];
  children?: string[];
}

function agent({ id, kind = "thread", model = OPUS, status = "idle", usage: used = usage(0, 0), transcript = [], children = [] }: Spec): AgentState {
  return {
    info: { id, kind, options: { model, effort: "high", mode: "autoEdit" } },
    status,
    usage: used,
    context: null,
    transcript,
    children,
    startedAt: at(120),
    activeSince: null,
    activeMs: 30 * MIN,
    endedAt: at(10),
  } as unknown as AgentState;
}

function agents(...specs: Spec[]): Record<string, AgentState> {
  return Object.fromEntries(specs.map((s) => [s.id, agent(s)]));
}

const THREAD = agents(
  {
    id: "t",
    usage: usage(100_000, 10_000, 400_000),
    children: ["s1", "f"],
    transcript: [
      user("fix it", 100),
      tool("bash", true, 99),
      tool("bash", false, 98),
      tool("bash", true, 97),
      tool("read_file", true, 96),
      tool("edit_file", true, 95, {}, "src/a.ts"),
      tool("edit_file", true, 94, {}, "src/a.ts"),
      tool("write_file", true, 93, {}, "artifact:plan.md"),
      tool("tasks", true, 92),
      tool("task", true, 91, { childAgentId: "s1" }),
      reply(90),
      checkpoint(89),
      user("and the test", 50),
      reply(49),
      reply(48),
      checkpoint(47),
    ],
  },
  {
    id: "s1",
    kind: "subagent",
    model: HAIKU,
    status: "done",
    usage: usage(200_000, 20_000),
    children: ["s2"],
    transcript: [user("look around", 91), tool("grep", true, 90), tool("glob", false, 89), tool("read_file", true, 88), reply(87)],
  },
  { id: "s2", kind: "subagent", model: HAIKU, status: "failed", usage: usage(50_000, 5_000), transcript: [tool("edit_file", true, 86, {}, "src/b.ts")] },
  // A fork is its own thread: nothing of it rolls up.
  { id: "f", kind: "fork", usage: usage(1_000_000, 1_000_000), transcript: [user("fork", 30), tool("bash", false, 29)] },
);

describe("threadStats", () => {
  const stats = threadStats(THREAD, "t", MODELS, NOW)!;

  it("counts the thread's own messages and checkpoints", () => {
    expect(stats.messages).toEqual({ sent: 2, replies: 3 });
    expect(stats.checkpoints).toBe(2);
  });

  it("counts tool calls with its subagents', leaving out bookkeeping and spawns", () => {
    // Thread: 3 bash, 1 read, 2 edits, 1 write; s1: grep, glob, read; s2: edit.
    expect(stats.tools.total).toBe(11);
    expect(stats.tools.failed).toBe(2);
    expect(stats.tools.successRate).toBeCloseTo(9 / 11);
    expect(stats.tools.kinds).toEqual([
      { label: "Commands", count: 3 },
      { label: "Edits", count: 3 },
      { label: "Reads", count: 2 },
      { label: "Searches", count: 2 },
      { label: "Writes", count: 1 },
    ]);
  });

  it("counts changed worktree files once, without artifacts", () => {
    expect(stats.filesChanged).toBe(2);
  });

  it("rolls subagents (and theirs) up, but not forks", () => {
    expect(stats.subagents).toEqual({ total: 2, running: 0, failed: 1 });
    expect(stats.tokens).toEqual({ input: 350_000, output: 35_000, cached: 400_000, total: 785_000 });
  });

  it("prices each model's usage at its own rate, most expensive first", () => {
    // Opus: 0.1M × $10 + 0.01M × $50 + 0.4M × $1 = $1.90. Haiku: 0.25M × $1 + 0.025M × $5 = $0.375.
    expect(stats.models.map((m) => [m.label, m.tokens])).toEqual([
      ["Opus", 510_000],
      ["Haiku", 275_000],
    ]);
    expect(stats.models[0].usd).toBeCloseTo(1.9);
    expect(stats.models[1].usd).toBeCloseTo(0.375);
    expect(stats.costUsd).toBeCloseTo(2.275);
  });

  it("knows when it last did something, unless something under it still runs", () => {
    expect(stats.lastActivityAt).toBe(at(10));
    const running = { ...THREAD, s2: { ...THREAD.s2, status: "working" as const } };
    expect(threadStats(running, "t", MODELS, NOW)!.lastActivityAt).toBeNull();
    expect(threadStats(running, "t", MODELS, NOW)!.subagents.running).toBe(1);
  });

  it("leaves the cost unknown when no model has a price", () => {
    const unpriced = threadStats(THREAD, "t", [model(OPUS, "Opus", null)], NOW)!;
    expect(unpriced.costUsd).toBeNull();
    expect(unpriced.models.map((m) => [m.label, m.usd])).toEqual([
      ["Opus", null],
      ["haiku", null],
    ]);
  });

  it("remembers a transcript's tally until the transcript changes", () => {
    const again = threadStats({ ...THREAD, t: { ...THREAD.t, usage: usage(1, 1) } }, "t", MODELS, NOW)!;
    expect(again.tools).toEqual(stats.tools);
    const added = threadStats({ ...THREAD, t: { ...THREAD.t, transcript: [...THREAD.t.transcript, tool("bash", false, 5)] } }, "t", MODELS, NOW)!;
    expect(added.tools.failed).toBe(3);
  });

  it("is null for a thread that's gone", () => {
    expect(threadStats(THREAD, "nope", MODELS, NOW)).toBeNull();
  });
});

describe("the card's text", () => {
  const stats = threadStats(THREAD, "t", MODELS, NOW)!;

  it("leads with time, cost, tokens and tool calls", () => {
    expect(cardSubtitle(stats, NOW)).toBe("Started 2h ago · last active 10m ago");
    expect(cardFigures(stats)).toEqual([
      { label: "Active", value: "30m 00s" },
      { label: "Cost", value: "$2.27" },
      { label: "Tokens", value: "785k" },
      { label: "Tool calls", value: "11", alert: "2 failed", note: "82% ok" },
    ]);
  });

  it("lists the rest, naming the top tool kinds and each model's cost", () => {
    expect(cardRows(stats)).toEqual([
      { label: "Messages", values: ["2 sent · 3 replies"] },
      { label: "Tools", values: ["Commands\u00a03 · Edits\u00a03 · Reads\u00a02 · 3 other"] },
      { label: "Subagents", values: ["2"], alert: "1 failed" },
      { label: "Tokens", values: ["350k in · 35k out · 400k cached"] },
      { label: "Files", values: ["2 changed · 2 checkpoints"] },
      { label: "Models", values: ["Opus · $1.90", "Haiku · $0.38"] },
    ]);
  });

  it("leaves out what's zero or unknown", () => {
    const fresh = threadStats(agents({ id: "n", transcript: [user("hi", 1)] }), "n", MODELS, NOW)!;
    expect(cardFigures({ ...fresh, activeMs: 0 })).toEqual([]);
    expect(cardRows(fresh)).toEqual([{ label: "Messages", values: ["1 sent"] }]);
  });

  it("shows tiny costs as under a cent", () => {
    expect(formatCost(0.001)).toBe("<$0.01");
    expect(formatCost(0)).toBe("$0.00");
    expect(formatCost(14.5)).toBe("$14.50");
  });
});
