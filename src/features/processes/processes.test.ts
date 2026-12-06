import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, ProcessInfo } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import {
  isBusy,
  processLabel,
  processRuntime,
  processState,
  RECENT_FINISHED,
  selectProcesses,
  selectProcessForCall,
  selectRunningProcessCount,
  selectRunningProcesses,
  shortCommand,
  stillRunningText,
  terminalName,
} from "./processes";

function thread(id: string, projectId = "p1"): AgentInfo {
  return {
    id,
    parentId: null,
    rootId: id,
    projectId,
    kind: "thread",
    title: id,
    color: 0,
    options: { model: "m", effort: "high", mode: "fullAuto" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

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

function stream(...events: [string, AgentEvent][]): Envelope[] {
  return events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i, event }));
}

const updated = (process: ProcessInfo): [string, AgentEvent] => [process.agentId, { type: "processUpdated", process }];

describe("processes in the agents state", () => {
  it("upserts by id and drops a deleted thread's processes", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", { type: "spawned", agent: thread("t1") }],
        ["t2", { type: "spawned", agent: thread("t2") }],
        updated(proc("a")),
        updated(proc("b", { threadId: "t2", agentId: "t2" })),
        updated(proc("a", { status: { state: "exited", code: 0 }, endedAt: 5, ports: [5173] })),
        ["t2", { type: "deleted" }],
      ),
    );
    expect(Object.keys(state.processes)).toEqual(["a"]);
    expect(state.processes.a).toMatchObject({ status: { state: "exited", code: 0 }, ports: [5173] });
  });

  it("lists running first (newest first), then the most recently finished", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", { type: "spawned", agent: thread("t1") }],
        ["t2", { type: "spawned", agent: thread("t2") }],
        ["t3", { type: "spawned", agent: thread("t3", "p2") }],
        updated(proc("old", { startedAt: 1, endedAt: 2, status: { state: "killed" } })),
        updated(proc("run1", { startedAt: 3 })),
        updated(proc("recent", { startedAt: 4, endedAt: 9, status: { state: "exited", code: 1 } })),
        updated(proc("run2", { startedAt: 5, threadId: "t2", agentId: "t2" })),
        updated(proc("elsewhere", { threadId: "t3", agentId: "t3" })),
      ),
    );
    expect(selectProcesses(state, { threadId: "t1" }).map((p) => p.id)).toEqual(["run1", "recent", "old"]);
    expect(selectProcesses(state, { projectId: "p1" }).map((p) => p.id)).toEqual(["run2", "run1", "recent", "old"]);
    expect(selectProcesses(state, {})).toEqual([]);
    expect(selectRunningProcessCount(state, "t1")).toBe(1);
  });

  it("keeps only the recent finished ones", () => {
    const finished = Array.from({ length: RECENT_FINISHED + 5 }, (_, i) =>
      updated(proc(`p${i}`, { startedAt: i, endedAt: i, status: { state: "exited", code: 0 } })),
    );
    const state = applyEvents(initialAgentsState, stream(["t1", { type: "spawned", agent: thread("t1") }], ...finished));
    const listed = selectProcesses(state, { threadId: "t1" });
    expect(listed).toHaveLength(RECENT_FINISHED);
    expect(listed[0].id).toBe(`p${RECENT_FINISHED + 4}`);
  });

  it("finds the process a call started, also after it changes", () => {
    let state = applyEvents(initialAgentsState, stream(updated(proc("a", { callId: "c1" }))));
    expect(selectProcessForCall(state, "c1")?.id).toBe("a");
    expect(selectProcessForCall(state, "c2")).toBeUndefined();
    state = applyEvents(state, [{ seq: 9, agentId: "t1", at: 9, event: { type: "processUpdated", process: proc("a", { callId: "c1", ports: [3000] }) } }]);
    expect(selectProcessForCall(state, "c1")?.ports).toEqual([3000]);
  });
});

describe("display helpers", () => {
  it("maps statuses to glyph states", () => {
    expect(processState({ state: "running" })).toBe("running");
    expect(processState({ state: "exited", code: 0 })).toBe("ok");
    expect(processState({ state: "exited", code: 2 })).toBe("failed");
    expect(processState({ state: "timedOut" })).toBe("failed");
    expect(processState({ state: "killed" })).toBe("killed");
  });

  it("measures runtime until the end, or until now while running", () => {
    expect(processRuntime(proc("a", { startedAt: 1000 }), 4000)).toBe(3000);
    expect(processRuntime(proc("a", { startedAt: 1000, endedAt: 1500 }), 4000)).toBe(500);
  });

  it("shortens commands to one line without a leading cd", () => {
    expect(shortCommand("cd /repo && npm run dev")).toBe("npm run dev");
    expect(shortCommand("echo a\necho b")).toBe("echo a …");
    expect(shortCommand("x".repeat(80), 10)).toBe(`${"x".repeat(9)}…`);
  });
});

describe("stillRunningText", () => {
  it("says nothing when nothing runs", () => {
    expect(stillRunningText([])).toBeNull();
  });

  it("names the ports of what still runs", () => {
    expect(stillRunningText([proc("a", { ports: [5173] })])).toBe("A process on :5173 is still running");
    expect(stillRunningText([proc("a", { ports: [5173] }), proc("b", { ports: [3000, 5173] })])).toBe(
      "2 processes on :3000, :5173 are still running",
    );
    expect(stillRunningText([proc("a", { ports: [] })])).toBe("A process is still running");
  });
});

describe("the user's terminals", () => {
  const shell = (id: string, overrides: Partial<ProcessInfo> = {}) => proc(id, { command: "/bin/zsh", terminal: true, ...overrides });

  it("are labeled as theirs, or by what runs in them", () => {
    expect(processLabel(shell("a"))).toBe("Your terminal");
    expect(processLabel(shell("a", { foreground: "vim" }))).toBe("vim");
    expect(processLabel(proc("b", { command: "cd web && pnpm dev" }))).toBe("pnpm dev");
  });

  it("are numbered per thread in the order they were opened", () => {
    const all = [shell("a", { startedAt: 5 }), shell("b", { startedAt: 9 }), proc("c", { startedAt: 1 }), shell("d", { threadId: "t2", startedAt: 1 })];
    const [first, second, , elsewhere] = all;
    expect([first, second, elsewhere].map((p) => terminalName(p, all))).toEqual(["Terminal 1", "Terminal 2", "Terminal 1"]);
  });

  it("count as still running only while a command runs in them", () => {
    expect(isBusy(shell("a"))).toBe(false);
    expect(isBusy(shell("a", { foreground: "npm" }))).toBe(true);
    expect(isBusy(shell("a", { foreground: "npm", status: { state: "killed" } }))).toBe(false);
    expect(isBusy(proc("b"))).toBe(true);

    const state = applyEvents(
      initialAgentsState,
      stream(["t1", { type: "spawned", agent: thread("t1") }], updated(shell("idle")), updated(shell("busy", { foreground: "cargo", startedAt: 2 }))),
    );
    expect(selectRunningProcesses(state, "t1").map((p) => p.id)).toEqual(["busy"]);
    expect(selectRunningProcessCount(state, "t1")).toBe(1);
  });
});
