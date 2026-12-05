import { describe, expect, it, vi } from "vitest";
import type { AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "./agents";
import { createBatcher, foldLive, nextFrame, type Schedule } from "./live-batch";

const info: AgentInfo = {
  id: "t1",
  parentId: null,
  rootId: "t1",
  projectId: "p1",
  kind: "thread",
  title: "t1",
  color: 0,
  options: { model: "claude-opus-5-5", effort: "high", mode: "autoEdit" },
  cwd: "/tmp",
  branch: null,
  forkedFrom: null,
  createdAt: 0,
};

const env = (seq: number, event: Envelope["event"]): Envelope => ({ seq, agentId: "t1", at: seq, event });
const spawned = applyEvents(initialAgentsState, [env(1, { type: "spawned", agent: info })]);

/** A schedule that runs only when the test says a frame has passed. */
function manualSchedule() {
  const queued = new Set<() => void>();
  const schedule: Schedule = (run) => {
    queued.add(run);
    return () => queued.delete(run);
  };
  const frame = () => {
    const runs = [...queued];
    queued.clear();
    runs.forEach((run) => run());
  };
  return { schedule, frame, pending: () => queued.size };
}

describe("foldLive", () => {
  it("gives each event the state from just before it, as if applied alone", () => {
    const envs = [
      env(2, { type: "status", status: "working", activity: null }),
      env(3, { type: "textDelta", text: "Hi" }),
      env(4, { type: "status", status: "idle", activity: null }),
    ];
    const { state, applied } = foldLive(spawned, envs);
    expect(state).toEqual(applyEvents(spawned, envs));
    expect(applied.map((a) => a.before.agents.t1.status)).toEqual(["idle", "working", "working"]);
    // Notifications read `before` to tell a finished turn: idle after working.
    expect(applied[2].before.agents.t1.transcript.at(-1)).toMatchObject({ kind: "text", text: "Hi" });
  });

  it("leaves out events the state already holds", () => {
    const { applied } = foldLive({ ...spawned, lastSeq: 3 }, [env(3, { type: "textDelta", text: "a" }), env(4, { type: "textDelta", text: "b" })]);
    expect(applied.map((a) => a.env.seq)).toEqual([4]);
  });
});

describe("createBatcher", () => {
  it("hands over everything pushed in a frame together, once", () => {
    const { schedule, frame, pending } = manualSchedule();
    const flush = vi.fn();
    const batch = createBatcher(flush, schedule);
    for (let i = 0; i < 200; i++) batch.push(i);
    expect(pending()).toBe(1);
    expect(flush).not.toHaveBeenCalled();
    frame();
    expect(flush).toHaveBeenCalledTimes(1);
    expect(flush.mock.calls[0][0]).toHaveLength(200);
    frame();
    expect(flush).toHaveBeenCalledTimes(1);
  });

  it("flushes now on request, and drops what's waiting when disposed", () => {
    const { schedule, frame, pending } = manualSchedule();
    const flush = vi.fn();
    const batch = createBatcher(flush, schedule);
    batch.push("a");
    batch.flush();
    expect(flush).toHaveBeenCalledWith(["a"]);
    expect(pending()).toBe(0);
    batch.push("b");
    batch.dispose();
    frame();
    expect(flush).toHaveBeenCalledTimes(1);
  });
});

describe("nextFrame", () => {
  it("still runs when a hidden window gets no frames", () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    vi.stubGlobal("requestAnimationFrame", () => 0);
    vi.stubGlobal("cancelAnimationFrame", () => {});
    try {
      const run = vi.fn();
      nextFrame(run);
      vi.advanceTimersByTime(50);
      expect(run).not.toHaveBeenCalled();
      vi.advanceTimersByTime(100);
      expect(run).toHaveBeenCalledTimes(1);
    } finally {
      vi.unstubAllGlobals();
      vi.useRealTimers();
    }
  });

  it("runs once when the frame comes first", () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    let frame = () => {};
    vi.stubGlobal("requestAnimationFrame", (fn: () => void) => ((frame = fn), 1));
    vi.stubGlobal("cancelAnimationFrame", () => {});
    try {
      const run = vi.fn();
      nextFrame(run);
      frame();
      vi.runAllTimers();
      expect(run).toHaveBeenCalledTimes(1);
    } finally {
      vi.unstubAllGlobals();
      vi.useRealTimers();
    }
  });
});
