import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, AgentKind, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentsState } from "@/store/agents";
import {
  AUTO_CLEANUP_HOURS,
  CLEANUP_IDLE_MS,
  CLEANUP_MIN_FINISHED,
  CLEANUP_MIN_OPEN,
  CLEANUP_SNOOZE_MS,
  countThreads,
  isAutoCleanupOn,
  isSnoozed,
  selectCleanup,
  threadsToReopen,
} from "./cleanup";

const HOUR = 3_600_000;
const NOW = 100 * HOUR;
const LONG_AGO = NOW - 2 * HOUR;

function info(id: string, kind: AgentKind = "thread", parentId: string | null = null, projectId = "p1"): AgentInfo {
  return {
    id,
    parentId,
    rootId: kind === "subagent" && parentId ? parentId : id,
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

type Step = [agentId: string, at: number, event: AgentEvent];

const spawn = (id: string, at: number, kind?: AgentKind, parentId?: string, projectId?: string): Step => [
  id,
  at,
  { type: "spawned", agent: info(id, kind, parentId ?? null, projectId) },
];
const status = (id: string, at: number, s: "working" | "waiting" | "idle" | "cancelled"): Step => [id, at, { type: "status", status: s, activity: null }];
/** A thread that ran one turn and went idle at `at`. */
const finishedThread = (id: string, at = LONG_AGO, projectId?: string): Step[] => [
  spawn(id, at - 1000, "thread", undefined, projectId),
  [id, at - 900, { type: "userMessage", turn: 1, text: "go" }],
  status(id, at - 800, "working"),
  status(id, at, "idle"),
];

function build(...steps: (Step | Step[])[]): AgentsState {
  const flat = steps.flatMap((s) => (Array.isArray(s[0]) ? (s as Step[]) : [s as Step]));
  const envs: Envelope[] = flat.map(([agentId, at, event], i) => ({ seq: i + 1, agentId, at, event }));
  return applyEvents(initialAgentsState, envs);
}

/** `finished` finished threads plus enough fresh, never-run ones to reach `open` in total. */
function project(finished: number, open = CLEANUP_MIN_OPEN): Step[][] {
  const done = Array.from({ length: finished }, (_, i) => finishedThread(`f${i}`));
  const fresh = Array.from({ length: Math.max(0, open - finished) }, (_, i) => [spawn(`n${i}`, LONG_AGO)]);
  return [...done, ...fresh];
}

const ids = (state: AgentsState, now = NOW) => selectCleanup(state, "p1", now).map((a) => a.info.id);

describe("selectCleanup", () => {
  it("offers finished threads once the project has enough open threads and enough are finished", () => {
    expect(ids(build(...project(CLEANUP_MIN_FINISHED)))).toHaveLength(CLEANUP_MIN_FINISHED);
  });

  it("offers nothing below either threshold", () => {
    expect(ids(build(...project(CLEANUP_MIN_FINISHED, CLEANUP_MIN_OPEN - 1)))).toEqual([]);
    expect(ids(build(...project(CLEANUP_MIN_FINISHED - 1)))).toEqual([]);
  });

  it("doesn't count threads already in Done as open", () => {
    const state = build(...project(CLEANUP_MIN_FINISHED + 1), ["f0", LONG_AGO, { type: "archived", archived: true, automatic: false }]);
    // One fewer open thread than the minimum now.
    expect(ids(state)).toEqual([]);
  });

  it("leaves out Done, running, waiting, pinned and recently touched threads", () => {
    const state = build(
      ...project(CLEANUP_MIN_FINISHED + 5, CLEANUP_MIN_OPEN + 2),
      ["f0", LONG_AGO, { type: "archived", archived: true, automatic: false }],
      status("f1", LONG_AGO, "working"),
      status("f2", LONG_AGO, "waiting"),
      ["f3", LONG_AGO, { type: "pinned", pinned: true }],
      finishedThread("recent", NOW - CLEANUP_IDLE_MS + 60_000),
    );
    expect(ids(state).sort()).toEqual(["f4", "f5", "f6", "f7", "f8"]);
  });

  it("leaves out threads with a stopped turn, a queued message or a busy subagent", () => {
    const state = build(
      ...project(CLEANUP_MIN_FINISHED + 3, CLEANUP_MIN_OPEN + 2),
      status("f0", LONG_AGO, "working"),
      status("f0", LONG_AGO + 1, "cancelled"),
      ["f1", LONG_AGO, { type: "messageQueued", messageId: "m", text: "more", mode: "queue" }],
      spawn("sub", LONG_AGO, "subagent", "f2"),
      status("sub", LONG_AGO, "working"),
    );
    expect(ids(state).sort()).toEqual(["f3", "f4", "f5", "f6"]);
  });

  it("counts a subagent's activity as touching its thread", () => {
    const state = build(...project(CLEANUP_MIN_FINISHED + 1), spawn("sub", NOW - 60_000, "subagent", "f0"));
    expect(ids(state)).not.toContain("f0");
  });

  it("only looks at the given project", () => {
    const other = Array.from({ length: CLEANUP_MIN_OPEN }, (_, i) => finishedThread(`o${i}`, LONG_AGO, "p2"));
    expect(ids(build(...other))).toEqual([]);
  });

  it("lists the longest untouched first", () => {
    const state = build(...project(CLEANUP_MIN_FINISHED - 1), finishedThread("oldest", LONG_AGO - HOUR));
    expect(ids(state)[0]).toBe("oldest");
  });

  it("recounts as time passes", () => {
    const state = build(...project(CLEANUP_MIN_FINISHED - 1), finishedThread("later", NOW));
    expect(ids(state)).toEqual([]);
    expect(ids(state, NOW + CLEANUP_IDLE_MS)).toHaveLength(CLEANUP_MIN_FINISHED);
  });
});

describe("isSnoozed", () => {
  const snooze = { count: 5, at: NOW };

  it("holds while the set doesn't grow, for about a day", () => {
    expect(isSnoozed(snooze, 5, NOW + HOUR)).toBe(true);
    expect(isSnoozed(snooze, 4, NOW + HOUR)).toBe(true);
    expect(isSnoozed(snooze, 5, NOW + CLEANUP_SNOOZE_MS)).toBe(false);
  });

  it("ends when more threads are finished", () => {
    expect(isSnoozed(snooze, 6, NOW + HOUR)).toBe(false);
  });

  it("is off without an answer", () => {
    expect(isSnoozed(undefined, 5, NOW)).toBe(false);
  });
});

describe("isAutoCleanupOn", () => {
  it("is on only when set, and no slower than what Always sets", () => {
    expect(isAutoCleanupOn(0)).toBe(false);
    expect(isAutoCleanupOn(24)).toBe(false);
    expect(isAutoCleanupOn(AUTO_CLEANUP_HOURS)).toBe(true);
    expect(isAutoCleanupOn(1)).toBe(true);
  });
});

describe("threadsToReopen", () => {
  it("reopens every moved thread still in Done", () => {
    const archive = (id: string): Step => [id, NOW, { type: "archived", archived: true, automatic: false }];
    const state = build(...project(4), archive("f0"), archive("f1"), archive("f2"), ["f2", NOW + 1, { type: "archived", archived: false, automatic: false }]);
    // f2 was reopened meanwhile, f3 never moved, and "gone" was deleted.
    expect(threadsToReopen(state, ["f0", "f1", "f2", "gone"])).toEqual(["f0", "f1"]);
  });
});

describe("countThreads", () => {
  it("says thread or threads", () => {
    expect(countThreads(1, "finished")).toBe("1 finished thread");
    expect(countThreads(7, "finished")).toBe("7 finished threads");
    expect(countThreads(2)).toBe("2 threads");
  });
});
