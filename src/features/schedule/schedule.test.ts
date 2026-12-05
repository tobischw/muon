import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, Reminder, Schedule } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentsState } from "@/store/agents";
import {
  baseLine,
  dependencies,
  dependencyStatus,
  dependencySummary,
  formatAt,
  pendingReminders,
  scheduleLine,
  selectReminderThreads,
  selectScheduledThreads,
} from "./schedule";

function info(id: string, parentId: string | null = null, title = id): AgentInfo {
  return {
    id,
    parentId,
    rootId: parentId ?? id,
    projectId: "p1",
    kind: parentId ? "subagent" : "thread",
    title,
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

function schedule(over: Partial<Schedule> = {}): Schedule {
  return {
    prompt: "Run a linter audit",
    trigger: [{ type: "afterThreads", threadIds: ["ui", "theme"], when: "allDone" }],
    state: "waiting",
    base: { threadId: null, branch: "main" },
    ...over,
  };
}

function build(...events: [string, AgentEvent][]): AgentsState {
  const envs: Envelope[] = events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i, event }));
  return applyEvents(initialAgentsState, envs);
}

/** A thread that ran one turn to the end. */
function finished(id: string, title = id): [string, AgentEvent][] {
  return [
    [id, { type: "spawned", agent: info(id, null, title) }],
    [id, { type: "userMessage", turn: 1, text: "go" }],
    [id, { type: "status", status: "working", activity: null }],
    [id, { type: "status", status: "idle", activity: null }],
  ];
}

describe("dependencyStatus", () => {
  it("counts a thread done once its turn ends, or once it's in Done", () => {
    const state = build(
      ...finished("a"),
      ["b", { type: "spawned", agent: info("b") }],
      ["b", { type: "archived", archived: true, automatic: false }],
      ["c", { type: "spawned", agent: info("c") }],
      ["c", { type: "userMessage", turn: 1, text: "go" }],
      ["c", { type: "status", status: "working", activity: null }],
    );
    expect(dependencyStatus(state.agents, "a")).toBe("done");
    expect(dependencyStatus(state.agents, "b")).toBe("done");
    expect(dependencyStatus(state.agents, "c")).toBe("running");
  });

  it("waits for a thread's subagents", () => {
    const state = build(
      ...finished("a"),
      ["s", { type: "spawned", agent: info("s", "a") }],
      ["s", { type: "status", status: "working", activity: null }],
    );
    expect(dependencyStatus(state.agents, "a")).toBe("running");
  });

  it("tells failed, stopped, deleted and scheduled threads apart", () => {
    const state = build(
      ["f", { type: "spawned", agent: info("f") }],
      ["f", { type: "status", status: "failed", activity: "boom" }],
      ["x", { type: "spawned", agent: info("x") }],
      ["x", { type: "status", status: "cancelled", activity: "Stopped" }],
      ["i", { type: "spawned", agent: info("i") }],
      ["i", { type: "status", status: "interrupted", activity: null }],
      ["q", { type: "spawned", agent: info("q") }],
      ["q", { type: "scheduled", schedule: schedule() }],
    );
    expect(dependencyStatus(state.agents, "f")).toBe("failed");
    expect(dependencyStatus(state.agents, "x")).toBe("stopped");
    expect(dependencyStatus(state.agents, "i")).toBe("stopped");
    expect(dependencyStatus(state.agents, "q")).toBe("scheduled");
    expect(dependencyStatus(state.agents, "gone")).toBe("deleted");
  });

  it("summarizes dependencies for the confirmation card", () => {
    const state = build(
      ["ui", { type: "spawned", agent: info("ui", null, "UI refactor") }],
      ["ui", { type: "status", status: "working", activity: null }],
      ...finished("theme", "Theme fixes"),
    );
    const deps = dependencies(state.agents, schedule().trigger);
    expect(dependencySummary(deps)).toBe("‘UI refactor’ (running), ‘Theme fixes’ (done)");
  });
});

describe("scheduleLine", () => {
  const now = new Date(2026, 11, 5, 9, 30).getTime();
  const at = (h: number, day = 5) => new Date(2026, 11, day, h, 0).getTime();

  it("names the one thread it still waits for, or counts them", () => {
    const state = build(
      ["ui", { type: "spawned", agent: info("ui", null, "UI refactor") }],
      ["theme", { type: "spawned", agent: info("theme", null, "Theme fixes") }],
    );
    expect(scheduleLine(schedule(), state.agents, now)).toBe("Waiting for 2 threads");
    const oneLeft = build(["ui", { type: "spawned", agent: info("ui", null, "UI refactor") }], ...finished("theme"));
    expect(scheduleLine(schedule(), oneLeft.agents, now)).toBe("Waiting for UI refactor");
  });

  it("shows times in local 24-hour time, with the day when it isn't today", () => {
    expect(scheduleLine(schedule({ trigger: [{ type: "at", time: at(18) }] }), {}, now)).toBe("At 18:00");
    expect(formatAt(at(8, 6), now)).toBe("Tomorrow 08:00");
    expect(formatAt(at(8, 9), now)).toBe("Dec 9, 08:00");
  });

  it("joins threads and a time, and says why it's blocked", () => {
    const state = build(["ui", { type: "spawned", agent: info("ui", null, "UI refactor") }]);
    const both = schedule({
      trigger: [
        { type: "afterThreads", threadIds: ["ui"], when: "allDone" },
        { type: "at", time: at(18) },
      ],
    });
    expect(scheduleLine(both, state.agents, now)).toBe("Waiting for UI refactor, then at 18:00");
    expect(scheduleLine(schedule({ state: "blocked", blockedReason: "UI refactor failed" }), state.agents, now)).toBe(
      "UI refactor failed",
    );
  });
});

describe("selectScheduledThreads", () => {
  it("lists pending scheduled threads outside Done, blocked first", () => {
    const state = build(
      ["a", { type: "spawned", agent: info("a") }],
      ["a", { type: "scheduled", schedule: schedule() }],
      ["b", { type: "spawned", agent: info("b") }],
      ["b", { type: "scheduled", schedule: schedule() }],
      ["b", { type: "scheduleBlocked", reason: "A dependency failed" }],
      ["c", { type: "spawned", agent: info("c") }],
      ["c", { type: "scheduled", schedule: schedule() }],
      ["c", { type: "scheduleFired", reason: "Run now" }],
      ["d", { type: "spawned", agent: info("d") }],
    );
    expect(selectScheduledThreads(state, "p1").map((a) => a.info.id)).toEqual(["b", "a"]);
  });
});

describe("reminders", () => {
  const at = (time: number) => [{ type: "at" as const, time }];
  const reminder = (id: string, time: number): Reminder => ({ id, message: `Say ${id}`, trigger: at(time), state: "waiting" });

  it("lists every thread's reminders, Done's too, blocked first, then the soonest", () => {
    const state = build(
      ["a", { type: "spawned", agent: info("a") }],
      ["a", { type: "reminderSet", reminder: reminder("late", 3_000) }],
      ["a", { type: "reminderSet", reminder: reminder("soon", 2_000) }],
      ["b", { type: "spawned", agent: info("b") }],
      ["b", { type: "reminderSet", reminder: reminder("missed", 1_000) }],
      ["b", { type: "reminderSet", reminder: { ...reminder("missed", 1_000), state: "blocked", blockedReason: "Its time passed" } }],
      ["b", { type: "archived", archived: true, automatic: true }],
      ["c", { type: "spawned", agent: info("c") }],
      ["c", { type: "reminderSet", reminder: reminder("gone", 500) }],
      ["c", { type: "reminderCancelled", reminderId: "gone" }],
    );
    const listed = pendingReminders(selectReminderThreads(state, "p1"));
    expect(listed.map((r) => [r.threadId, r.reminder.id])).toEqual([["b", "missed"], ["a", "soon"], ["a", "late"]]);
  });

  it("reads like a scheduled thread's line", () => {
    const now = new Date(2026, 11, 5, 12, 0).getTime();
    const time = new Date(2026, 11, 5, 18, 10).getTime();
    expect(scheduleLine(reminder("hi", time), {}, now)).toBe("At 18:10");
  });
});

describe("baseLine", () => {
  it("says which branch it builds on", () => {
    const state = build(["ui", { type: "spawned", agent: info("ui", null, "UI refactor") }]);
    expect(baseLine({ threadId: "ui", branch: "muon/ui-refactor-ab12" }, state.agents)).toBe("Builds on the ‘UI refactor’ branch");
    expect(baseLine({ threadId: null, branch: "main" }, state.agents)).toBe("Starts from main");
    expect(baseLine({ threadId: null, branch: null }, state.agents)).toBeNull();
  });
});
