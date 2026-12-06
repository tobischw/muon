import { describe, expect, it } from "vitest";
import { matchesQuery } from "@/components/search/search";
import type { ProcessInfo } from "@/lib/protocol";
import {
  finishedForcedOpen,
  groupProcesses,
  isNarrowed,
  listNotice,
  matchesStatus,
  NO_FILTER,
  processAgents,
  searchCount,
  searchText,
  type ProcessFilter,
} from "./process-filter";

function proc(id: string, overrides: Partial<ProcessInfo> = {}): ProcessInfo {
  return {
    id,
    agentId: "t1",
    threadId: "t1",
    callId: null,
    command: "npm run dev",
    cwd: "/tmp",
    background: true,
    pid: 1,
    startedAt: 0,
    endedAt: null,
    status: { state: "running" },
    ports: [],
    ...overrides,
  };
}

const TITLES: Record<string, string> = { t1: "Fix login", s1: "Test runner" };
const titleOf = (id: string) => TITLES[id];

const exited = (code: number, endedAt: number) => ({ status: { state: "exited" as const, code }, endedAt });

const PROCESSES = [
  proc("dev", { startedAt: 1, ports: [5173] }),
  proc("watch", { startedAt: 4, command: "cargo watch -x test", agentId: "s1" }),
  proc("lint", { startedAt: 2, command: "pnpm lint", ...exited(0, 3) }),
  proc("test", { startedAt: 3, command: "pnpm test", agentId: "s1", ...exited(1, 8) }),
  proc("build", { startedAt: 5, command: "pnpm build", status: { state: "killed" }, endedAt: 6 }),
  proc("slow", { startedAt: 6, command: "sleep 99", status: { state: "timedOut" }, endedAt: 7 }),
];

const ids = (processes: ProcessInfo[]) => processes.map((p) => p.id);
const group = (filter: Partial<ProcessFilter>) => groupProcesses(PROCESSES, { ...NO_FILTER, ...filter }, titleOf);

describe("matching", () => {
  it("searches the command, the agent's and thread's titles, and ports", () => {
    const text = searchText(proc("a", { agentId: "s1", ports: [3000] }), titleOf);
    expect(matchesQuery(text, "test runner")).toBe(true);
    expect(matchesQuery(text, "fix login")).toBe(true);
    expect(matchesQuery(text, ":3000")).toBe(true);
    expect(matchesQuery(text, "3000 npm")).toBe(true);
  });

  it("filters by status, counting timeouts as failed", () => {
    const failed = PROCESSES.filter((p) => matchesStatus(p, "failed"));
    expect(ids(failed)).toEqual(["test", "slow"]);
    expect(PROCESSES.filter((p) => matchesStatus(p, "finished"))).toHaveLength(4);
  });
});

describe("grouping", () => {
  it("puts running first by start and finished by end, newest first", () => {
    const groups = group({});
    expect(ids(groups.running)).toEqual(["watch", "dev"]);
    expect(ids(groups.finished)).toEqual(["test", "slow", "build", "lint"]);
  });

  it("counts each status choice under the current query and agent", () => {
    expect(group({}).counts).toEqual({ all: 6, running: 2, finished: 4, failed: 2 });
    expect(group({ query: "pnpm", status: "running" }).counts).toEqual({ all: 3, running: 0, finished: 3, failed: 1 });
    expect(group({ agentId: "s1" }).counts).toEqual({ all: 2, running: 1, finished: 1, failed: 1 });
  });

  it("applies the status, agent and query together", () => {
    expect(ids(group({ status: "failed" }).finished)).toEqual(["test", "slow"]);
    expect(group({ status: "running" }).finished).toEqual([]);
    expect(ids(group({ agentId: "s1", query: "pnpm" }).finished)).toEqual(["test"]);
    expect(ids(group({ query: "5173" }).running)).toEqual(["dev"]);
  });

  it("opens the finished group while searching or filtering to finished ones", () => {
    expect(finishedForcedOpen(NO_FILTER)).toBe(false);
    expect(finishedForcedOpen({ ...NO_FILTER, query: "  " })).toBe(false);
    expect(finishedForcedOpen({ ...NO_FILTER, query: "pnpm" })).toBe(true);
    expect(finishedForcedOpen({ ...NO_FILTER, status: "failed" })).toBe(true);
    expect(finishedForcedOpen({ ...NO_FILTER, status: "running" })).toBe(false);
  });

  it("knows when a filter narrows the list and which agents there are", () => {
    expect(isNarrowed(NO_FILTER)).toBe(false);
    expect(isNarrowed({ ...NO_FILTER, agentId: "s1" })).toBe(true);
    expect(processAgents(PROCESSES)).toEqual(["t1", "s1"]);
    expect(processAgents([PROCESSES[0], PROCESSES[1]])).toEqual(["s1", "t1"]);
  });

  it("says plainly when there's nothing to show", () => {
    const empty = groupProcesses([], NO_FILTER, titleOf);
    expect(listNotice(0, empty, NO_FILTER)).toBe("No processes yet");
    expect(listNotice(6, group({}), NO_FILTER)).toBeNull();
    const finishedOnly = groupProcesses(PROCESSES.slice(2), NO_FILTER, titleOf);
    expect(listNotice(4, finishedOnly, NO_FILTER)).toBe("Nothing running");
    expect(listNotice(4, finishedOnly, { ...NO_FILTER, query: "pnpm" })).toBeNull();
    expect(listNotice(4, empty, { ...NO_FILTER, status: "running" })).toBe("Nothing running");
    expect(listNotice(6, empty, { ...NO_FILTER, status: "failed" })).toBe("No matches");
    // The search field says when a query matches nothing.
    expect(listNotice(6, empty, { ...NO_FILTER, query: "zzz" })).toBeNull();
    expect(searchCount(empty, { ...NO_FILTER, query: "zzz" })).toBe(0);
    expect(searchCount(group({}), NO_FILTER)).toBeNull();
  });
});
