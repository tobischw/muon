import { describe, expect, it } from "vitest";
import { state, thread } from "./merge-fixtures";
import { dueReminders, reminderText, type ReminderInput } from "./reminders";

const HOUR = 3_600_000;

function due(over: Partial<ReminderInput>): string[] {
  const input: ReminderInput = {
    threads: [],
    reminded: {},
    now: 3 * HOUR,
    hours: 2,
    whenFinished: "ask",
    canMergeIn: () => true,
    ...over,
  };
  return dueReminders(input).map((t) => t.info.id);
}

describe("dueReminders", () => {
  it("reminds about a finished thread once it sat unmerged for the set hours", () => {
    const threads = [thread(state(), [], { stoppedAt: 0 })];
    expect(due({ threads, now: 2 * HOUR - 1 })).toEqual([]);
    expect(due({ threads, now: 2 * HOUR })).toEqual(["t1"]);
  });

  it("reminds once per commit of the branch", () => {
    const threads = [thread(state({ head: "abc" }), [], { stoppedAt: 0 })];
    expect(due({ threads, reminded: { t1: "abc" } })).toEqual([]);
    const moved = [thread(state({ head: "def" }), [], { stoppedAt: 0 })];
    expect(due({ threads: moved, reminded: { t1: "abc" } })).toEqual(["t1"]);
  });

  it("stays quiet when off, told not to ask, or the thread isn't finished, merged-ready or yours to merge", () => {
    const threads = [thread(state(), [], { stoppedAt: 0 })];
    expect(due({ threads, hours: 0 })).toEqual([]);
    expect(due({ threads, whenFinished: "never" })).toEqual([]);
    expect(due({ threads, canMergeIn: () => false })).toEqual([]);
    const working = [thread(state(), [{ type: "status", status: "working", activity: null }], { stoppedAt: 0 })];
    expect(due({ threads: working })).toEqual([]);
    const done = [thread(state(), [{ type: "archived", archived: true, automatic: false }], { stoppedAt: 0 })];
    expect(due({ threads: done })).toEqual([]);
    expect(due({ threads: [thread(state({ ahead: 0, behind: 3 }), [], { stoppedAt: 0 })] })).toEqual([]);
    expect(due({ threads: [thread(state({ uncommitted: true }), [], { stoppedAt: 0 })] })).toEqual([]);
  });

  it("lists the longest waiting first", () => {
    const threads = [
      thread(state(), [], { id: "recent", stoppedAt: HOUR / 2 }),
      thread(state(), [], { id: "oldest", stoppedAt: 0 }),
    ];
    expect(due({ threads })).toEqual(["oldest", "recent"]);
  });
});

describe("reminderText", () => {
  it("names one thread, or counts several", () => {
    expect(reminderText([thread(state({ ahead: 1 }))])).toEqual({
      title: "“Thread t1” isn't merged",
      description: "1 commit not on main",
    });
    expect(reminderText([thread(state()), thread(state(), [], { id: "t2" })]).title).toBe("2 finished threads aren't merged");
  });
});
