import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, RecurringSchedule } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import {
  defaultRepeat,
  describeRecurrence,
  draftFromSchedule,
  lastRunLabel,
  nextRunLabel,
  originLine,
  recurrenceOf,
  recurringProblem,
  repeatFrom,
  repeatProblem,
  requestOf,
  runsOf,
  sortSchedules,
  toggleDay,
  whenLabel,
  type RepeatDraft,
} from "./recurring";

// Monday, December 7, 2026, 10:00 local time.
const NOW = new Date(2026, 11, 7, 10, 0).getTime();
const at = (day: number, hour: number, minute = 0) => new Date(2026, 11, day, hour, minute).getTime();
const OPTIONS = { model: "m", effort: "low", mode: "autoEdit" } as const;

function schedule(over: Partial<RecurringSchedule> = {}): RecurringSchedule {
  return {
    id: "r1",
    projectId: "p1",
    title: "Weekly dependency check",
    prompt: "Update the dependencies",
    recurrence: { type: "weekly", days: [1], at: { hour: 9, minute: 0 } },
    timeZone: "Europe/Berlin",
    fetchFirst: false,
    options: OPTIONS,
    enabled: true,
    nextRun: at(14, 9),
    createdAt: 0,
    ...over,
  };
}

describe("the repeat picker", () => {
  it("starts weekly on today's weekday at 9:00", () => {
    const draft = defaultRepeat(NOW);
    expect(draft).toMatchObject({ kind: "weekly", time: "09:00", days: [1], dayOfMonth: 7 });
    expect(recurrenceOf(draft, NOW)).toEqual({ type: "weekly", days: [1], at: { hour: 9, minute: 0 } });
  });

  it("keeps every kind's fields while switching between them", () => {
    let draft: RepeatDraft = { ...defaultRepeat(NOW), time: "17:30" };
    draft = toggleDay(toggleDay(draft, 4), 1);
    expect(draft.days).toEqual([4]);
    draft = { ...draft, kind: "monthly", dayOfMonth: 31 };
    expect(recurrenceOf(draft, NOW)).toEqual({ type: "monthly", day: 31, at: { hour: 17, minute: 30 } });
    draft = { ...draft, kind: "weekly" };
    expect(recurrenceOf(draft, NOW)).toEqual({ type: "weekly", days: [4], at: { hour: 17, minute: 30 } });
    expect(recurrenceOf({ ...draft, kind: "weekdays" }, NOW)).toEqual({ type: "weekly", days: [1, 2, 3, 4, 5], at: { hour: 17, minute: 30 } });
    expect(recurrenceOf({ ...draft, kind: "daily" }, NOW)).toEqual({ type: "daily", at: { hour: 17, minute: 30 } });
    expect(recurrenceOf({ ...draft, kind: "cron", cron: " 0  9 * * 1 " }, NOW)).toEqual({ type: "cron", expression: "0 9 * * 1" });
  });

  it("starts every few hours at the picked time, today or tomorrow", () => {
    const hours: RepeatDraft = { ...defaultRepeat(NOW), kind: "hours", hours: 6, time: "12:00" };
    expect(recurrenceOf(hours, NOW)).toEqual({ type: "everyHours", hours: 6, from: at(7, 12) });
    expect(recurrenceOf({ ...hours, time: "08:00" }, NOW)).toEqual({ type: "everyHours", hours: 6, from: at(8, 8) });
  });

  it("reads a recurrence back into the picker", () => {
    expect(repeatFrom({ type: "weekly", days: [1, 2, 3, 4, 5], at: { hour: 8, minute: 5 } }, NOW)).toMatchObject({ kind: "weekdays", time: "08:05" });
    expect(repeatFrom({ type: "weekly", days: [2, 4], at: { hour: 9, minute: 0 } }, NOW)).toMatchObject({ kind: "weekly", days: [2, 4] });
    expect(repeatFrom({ type: "everyHours", hours: 3, from: at(7, 13, 15) }, NOW)).toMatchObject({ kind: "hours", hours: 3, time: "13:15" });
    expect(repeatFrom({ type: "monthly", day: 15, at: { hour: 9, minute: 0 } }, NOW)).toMatchObject({ kind: "monthly", dayOfMonth: 15 });
    expect(repeatFrom({ type: "cron", expression: "0 9 1 */3 *" }, NOW)).toMatchObject({ kind: "cron", cron: "0 9 1 */3 *" });
    // The rest keep their defaults, so switching kinds starts somewhere sensible.
    expect(repeatFrom({ type: "daily", at: { hour: 6, minute: 0 } }, NOW)).toMatchObject({ kind: "daily", time: "06:00", days: [1] });
  });

  it("says what's missing", () => {
    const draft = defaultRepeat(NOW);
    expect(repeatProblem(draft)).toBeNull();
    expect(repeatProblem({ ...draft, days: [] })).toBe("Pick at least one day.");
    expect(repeatProblem({ ...draft, time: "25:00" })).toBe("Pick a time.");
    expect(repeatProblem({ ...draft, kind: "hours", hours: 0 })).toBe("Every 1 to 744 hours.");
    expect(repeatProblem({ ...draft, kind: "monthly", dayOfMonth: 32 })).toBe("A day from 1 to 31.");
    expect(repeatProblem({ ...draft, kind: "cron", cron: "0 9 * *" })).toMatch(/5 fields/);
    // A weekly schedule's empty days don't matter once it's daily.
    expect(repeatProblem({ ...draft, kind: "daily", days: [] })).toBeNull();
  });

  it("checks the whole schedule and builds the request", () => {
    const draft = { title: " Weekly check ", repeat: defaultRepeat(NOW), base: " origin/main ", fetchFirst: true, folderId: "f1" };
    expect(recurringProblem({ ...draft, title: " " }, "x")).toBe("Name it.");
    expect(recurringProblem(draft, "  ")).toBe("Say what each run should do.");
    expect(recurringProblem(draft, "Update")).toBeNull();
    expect(requestOf(draft, " Update ", OPTIONS, NOW, "Europe/Berlin")).toEqual({
      title: "Weekly check",
      prompt: "Update",
      recurrence: { type: "weekly", days: [1], at: { hour: 9, minute: 0 } },
      timeZone: "Europe/Berlin",
      base: "origin/main",
      fetchFirst: true,
      options: OPTIONS,
      folderId: "f1",
    });
    expect(requestOf({ ...draft, base: "" }, "Update", OPTIONS, NOW, "UTC").base).toBeNull();
    expect(draftFromSchedule(schedule({ base: "origin/main", folderId: "f1" }), NOW)).toMatchObject({ title: "Weekly dependency check", base: "origin/main", folderId: "f1" });
  });
});

describe("how a schedule reads", () => {
  it("describes how it repeats", () => {
    const nine = { hour: 9, minute: 0 };
    expect(describeRecurrence({ type: "weekly", days: [1], at: nine })).toBe("Every Monday at 9:00");
    expect(describeRecurrence({ type: "weekly", days: [1, 2, 3, 4, 5], at: nine })).toBe("Weekdays at 9:00");
    expect(describeRecurrence({ type: "weekly", days: [0, 6], at: { hour: 10, minute: 30 } })).toBe("Weekends at 10:30");
    expect(describeRecurrence({ type: "weekly", days: [1, 3, 5], at: nine })).toBe("Mon, Wed and Fri at 9:00");
    expect(describeRecurrence({ type: "daily", at: nine })).toBe("Every day at 9:00");
    expect(describeRecurrence({ type: "everyHours", hours: 1, from: 0 })).toBe("Every hour");
    expect(describeRecurrence({ type: "everyHours", hours: 4, from: 0 })).toBe("Every 4 hours");
    expect(describeRecurrence({ type: "monthly", day: 1, at: nine })).toBe("Monthly on the 1st at 9:00");
    expect(describeRecurrence({ type: "monthly", day: 22, at: nine })).toBe("Monthly on the 22nd at 9:00");
    expect(describeRecurrence({ type: "monthly", day: 13, at: nine })).toBe("Monthly on the 13th at 9:00");
    expect(describeRecurrence({ type: "cron", expression: "0 9 * * 1" })).toBe("Cron: 0 9 * * 1");
  });

  it("labels the next run by weekday within a week", () => {
    expect(nextRunLabel(schedule(), NOW)).toBe("Mon 9:00");
    expect(nextRunLabel(schedule({ nextRun: at(7, 18, 30) }), NOW)).toBe("Today 18:30");
    expect(nextRunLabel(schedule({ nextRun: at(8, 9) }), NOW)).toBe("Tue 9:00");
    expect(nextRunLabel(schedule({ nextRun: at(15, 9) }), NOW)).toBe("Dec 15, 9:00");
    expect(nextRunLabel(schedule({ enabled: false, nextRun: undefined }), NOW)).toBe("Off");
    expect(nextRunLabel(schedule({ nextRun: undefined }), NOW)).toBe("Not again");
  });

  it("labels the last run, missed ones included", () => {
    expect(lastRunLabel({ type: "missed", due: at(7, 9) }, NOW)).toBe("Missed Today 9:00");
    expect(lastRunLabel({ type: "missed", due: at(3, 9) }, NOW)).toBe("Missed Thu 9:00");
    expect(lastRunLabel({ type: "started", due: at(1, 9), threadId: "t1" }, NOW)).toBe("Ran Tue 9:00");
    expect(lastRunLabel({ type: "failed", due: new Date(2026, 9, 30, 9).getTime(), error: "x" }, NOW)).toBe("Couldn't run Oct 30, 9:00");
    // A week back is ambiguous with the coming one, so it gets its date.
    expect(lastRunLabel({ type: "started", due: at(0, 9), threadId: "t1" }, NOW)).toBe("Ran Nov 30, 9:00");
    expect(whenLabel(at(14, 9, 5), NOW)).toBe("Mon 9:05");
  });

  it("says where a run came from, keeping acronyms", () => {
    expect(originLine("Weekly dependency check")).toBe("From the weekly dependency check");
    expect(originLine("CI audit")).toBe("From the CI audit");
  });

  it("orders schedules by their next run, off ones last", () => {
    const sorted = sortSchedules([
      schedule({ id: "off", title: "A", enabled: false, nextRun: undefined }),
      schedule({ id: "later", nextRun: at(9, 9) }),
      schedule({ id: "soon", nextRun: at(7, 12) }),
    ]);
    expect(sorted.map((s) => s.id)).toEqual(["soon", "later", "off"]);
  });
});

describe("a schedule's runs", () => {
  function spawned(id: string, createdAt: number, scheduleId: string | null): Envelope[] {
    const info: AgentInfo = {
      id,
      parentId: null,
      rootId: id,
      projectId: "p1",
      kind: "thread",
      title: id,
      color: 0,
      options: OPTIONS,
      cwd: "/tmp",
      branch: null,
      forkedFrom: null,
      createdAt,
    };
    const events: AgentEvent[] = [{ type: "spawned", agent: info }];
    if (scheduleId) {
      events.push({
        type: "scheduled",
        schedule: {
          prompt: "Update",
          trigger: [{ type: "at", time: createdAt }],
          state: "fired",
          base: { threadId: null, branch: "main" },
          recurring: { scheduleId, title: "Weekly dependency check" },
        },
      });
    }
    return events.map((event, i) => ({ seq: createdAt + i, agentId: id, at: createdAt, event }));
  }

  it("open with where they came from", () => {
    const fired: Envelope = { seq: 9, agentId: "t1", at: 1, event: { type: "scheduleFired", reason: "Every Monday at 9:00" } };
    const state = applyEvents(initialAgentsState, [...spawned("t1", 1, "r1"), fired]);
    const item = state.agents.t1.transcript.find((i) => i.kind === "scheduleFired");
    expect(item).toMatchObject({ reason: "Every Monday at 9:00", origin: "Weekly dependency check" });
  });

  it("are the threads it started, newest first", () => {
    const state = applyEvents(initialAgentsState, [...spawned("t1", 1, "r1"), ...spawned("t2", 2, null), ...spawned("t3", 3, "r1"), ...spawned("t4", 4, "r2")]);
    expect(runsOf(state.agents, "r1").map((a) => a.info.id)).toEqual(["t3", "t1"]);
  });
});
