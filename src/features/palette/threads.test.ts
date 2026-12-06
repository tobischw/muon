import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, AgentStatus, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentState } from "@/store/agents";
import {
  paletteFilter,
  paletteRows,
  recentPaletteThreads,
  sameRows,
  searchPaletteThreads,
  threadItemValue,
  transcriptIndex,
} from "./threads";

type Step = [string, number, AgentEvent];

function info(id: string, title: string, projectId: string, createdAt: number, parentId: string | null): AgentInfo {
  return {
    id,
    parentId,
    rootId: parentId ?? id,
    projectId,
    kind: parentId ? "subagent" : "thread",
    title,
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt,
  };
}

const spawn = (id: string, at: number, opts: { title?: string; project?: string; parentId?: string } = {}): Step => [
  id,
  at,
  { type: "spawned", agent: info(id, opts.title ?? id, opts.project ?? "p1", at, opts.parentId ?? null) },
];
const user = (id: string, at: number, text: string): Step => [id, at, { type: "userMessage", turn: 1, text }];
const answer = (id: string, at: number, text: string): Step => [id, at, { type: "textDelta", text }];
const tool = (id: string, at: number, title: string): Step => [
  id,
  at,
  { type: "toolStarted", call: { id: `c${at}`, name: "bash", title, detail: title, childAgentId: null } },
];
const status = (id: string, at: number, s: AgentStatus): Step => [id, at, { type: "status", status: s, activity: null }];
const archive = (id: string, at: number): Step => [id, at, { type: "archived", archived: true, automatic: false }];

function build(steps: Step[]) {
  const envs: Envelope[] = steps.map(([agentId, at, event], i) => ({ seq: i + 1, agentId, at, event }));
  return applyEvents(initialAgentsState, envs).agents;
}

const ids = (rows: readonly { thread: AgentState }[]) => rows.map((r) => r.thread.info.id);
const known = new Set(["p1", "p2"]);
const DAY = 24 * 60 * 60 * 1000;

describe("transcriptIndex", () => {
  it("keeps user messages and each turn's final answer, not intermediate text", () => {
    const agents = build([
      spawn("t", 0),
      user("t", 1, "Fix the login bug"),
      answer("t", 2, "Looking at auth.ts"),
      tool("t", 3, "lots of output"),
      answer("t", 4, "Fixed: the token expired early"),
      status("t", 5, "working"),
      status("t", 6, "idle"),
    ]);
    expect(transcriptIndex(agents.t.transcript).texts).toEqual(["Fix the login bug", "Fixed: the token expired early"]);
  });

  it("is built once per transcript version", () => {
    const agents = build([spawn("t", 0), user("t", 1, "hello")]);
    expect(transcriptIndex(agents.t.transcript)).toBe(transcriptIndex(agents.t.transcript));
  });
});

describe("searchPaletteThreads", () => {
  const now = 100 * DAY;

  it("finds threads in every project, Done included, title matches first", () => {
    const agents = build([
      spawn("body", 99 * DAY, { title: "Checkout" }),
      user("body", 99 * DAY, "the webhook times out"),
      spawn("title", 10 * DAY, { title: "Webhook retries", project: "p2" }),
      archive("title", 11 * DAY),
      spawn("none", 99 * DAY, { title: "Docs" }),
    ]);
    const rows = searchPaletteThreads(agents, "webhook", known, now);
    expect(ids(rows)).toEqual(["title", "body"]);
    expect(rows[0].snippet).toBeNull();
    expect(rows[1].snippet).toBe("the webhook times out");
  });

  it("needs every term, across the title and the messages", () => {
    const agents = build([spawn("t", 0, { title: "Stripe" }), user("t", 1, "webhook timeout")]);
    expect(ids(searchPaletteThreads(agents, "stripe timeout", known, now))).toEqual(["t"]);
    expect(searchPaletteThreads(agents, "stripe refund", known, now)).toEqual([]);
  });

  it("boosts live and recent threads among equal matches", () => {
    const agents = build([
      spawn("old", 1 * DAY, { title: "Deploy a" }),
      spawn("recent", 99 * DAY, { title: "Deploy b" }),
      spawn("live", 2 * DAY, { title: "Deploy c" }),
      status("live", 2 * DAY, "working"),
    ]);
    expect(ids(searchPaletteThreads(agents, "deploy", known, now))).toEqual(["live", "recent", "old"]);
  });

  it("skips subagents, threads of unknown projects, and tool output; stops at the limit", () => {
    const agents = build([
      spawn("t", 0, { title: "Parent" }),
      spawn("sub", 1, { title: "Grep sub", parentId: "t" }),
      spawn("gone", 2, { title: "Grep gone", project: "removed" }),
      tool("t", 3, "grep output"),
      spawn("a", 4, { title: "Grep a" }),
      spawn("b", 5, { title: "Grep b" }),
    ]);
    expect(ids(searchPaletteThreads(agents, "grep", known, now)).sort()).toEqual(["a", "b"]);
    expect(searchPaletteThreads(agents, "grep", known, now, 1)).toHaveLength(1);
    expect(searchPaletteThreads(agents, "  ", known, now)).toEqual([]);
  });
});

describe("recentPaletteThreads", () => {
  it("lists the most recently active threads across projects, outside Done", () => {
    const agents = build([
      spawn("a", 1),
      spawn("b", 2, { project: "p2" }),
      spawn("c", 3),
      spawn("done", 9),
      archive("done", 10),
      user("a", 20, "back to this"),
    ]);
    expect(recentPaletteThreads(agents, known, 2).map((t) => t.info.id)).toEqual(["a", "c"]);
  });
});

describe("paletteRows", () => {
  const now = 100 * DAY;

  it("lists the recent threads before anything is typed, then the matches with their snippets", () => {
    const agents = build([spawn("a", 1, { title: "Deploy" }), spawn("b", 2, { title: "Docs" }), user("b", 3, "deploy notes")]);
    expect(paletteRows(agents, " ", known, now).map((r) => [r.id, r.snippet])).toEqual([
      ["b", null],
      ["a", null],
    ]);
    expect(paletteRows(agents, "deploy", known, now).map((r) => [r.id, r.title, r.snippet])).toEqual([
      ["a", "Deploy", null],
      ["b", "Docs", "deploy notes"],
    ]);
  });

  it("stays the same while a listed thread streams its reply, and changes with its status", () => {
    const steps: Step[] = [spawn("a", 1), spawn("b", 2), user("a", 3, "hello"), status("a", 4, "working"), answer("a", 5, "Look")];
    const rows = paletteRows(build(steps), "", known, now);
    expect(sameRows(rows, paletteRows(build([...steps, answer("a", 6, "ing at it")]), "", known, now))).toBe(true);
    expect(sameRows(rows, paletteRows(build([...steps, status("a", 7, "idle")]), "", known, now))).toBe(false);
    expect(sameRows(rows, [...rows].reverse())).toBe(false);
    expect(sameRows(rows, rows.slice(1))).toBe(false);
  });
});

describe("paletteFilter", () => {
  it("scores thread rows by rank, below an exact command match", () => {
    const first = paletteFilter(threadItemValue("x", 0), "deploy");
    const second = paletteFilter(threadItemValue("y", 1), "deploy");
    expect(first).toBeGreaterThan(second);
    expect(second).toBeGreaterThan(0);
    expect(paletteFilter("Settings", "settings")).toBeGreaterThan(first);
    expect(paletteFilter("Settings", "zzz")).toBe(0);
  });
});
