import { describe, expect, it } from "vitest";
import {
  draftFrom,
  draftProblem,
  editOf,
  emptyDraft,
  fromLocalInput,
  isScheduleShortcut,
  nextHour,
  toLocalInput,
  toggleThread,
  triggerOf,
} from "./picker";

describe("schedule picker", () => {
  const six = new Date(2026, 11, 5, 18, 0).getTime();

  it("turns threads and a time into conditions that must all hold", () => {
    const draft = { ...emptyDraft("Lint"), threadIds: ["ui"], time: "2026-12-05T18:00" };
    expect(triggerOf(draft)).toEqual([
      { type: "afterThreads", threadIds: ["ui"], when: "allDone" },
      { type: "at", time: six },
    ]);
    expect(triggerOf(emptyDraft("Lint"))).toEqual([]);
  });

  it("round-trips a trigger through a draft", () => {
    const trigger = [
      { type: "afterThreads" as const, threadIds: ["a", "b"], when: "anyDone" as const },
      { type: "at" as const, time: six },
    ];
    expect(triggerOf(draftFrom("Lint", trigger))).toEqual(trigger);
  });

  it("needs a prompt and something to wait for", () => {
    expect(draftProblem(emptyDraft(""))).toMatch(/what it should do/);
    expect(draftProblem(emptyDraft("Lint"))).toMatch(/threads to wait for, or a time/);
    expect(draftProblem(toggleThread(emptyDraft("Lint"), "ui"))).toBeNull();
    expect(draftProblem({ ...emptyDraft("Lint"), time: "soon" })).toMatch(/isn’t valid/);
  });

  it("toggles threads and sends a title only when typed", () => {
    const picked = toggleThread(toggleThread(emptyDraft(" Lint "), "a"), "b");
    expect(toggleThread(picked, "a").threadIds).toEqual(["b"]);
    expect(editOf(picked)).toEqual({ prompt: "Lint", trigger: triggerOf(picked) });
    expect(editOf({ ...picked, title: "Audit" }).title).toBe("Audit");
  });

  it("reads and writes local datetime values", () => {
    expect(toLocalInput(six)).toBe("2026-12-05T18:00");
    expect(fromLocalInput("2026-12-05T18:00")).toBe(six);
    expect(fromLocalInput("")).toBeNull();
    expect(nextHour(new Date(2026, 11, 5, 17, 20).getTime())).toBe("2026-12-05T18:00");
  });

  it("opens on ⌘⇧↵", () => {
    const chord = { key: "Enter", shiftKey: true, metaKey: true, ctrlKey: false };
    expect(isScheduleShortcut(chord)).toBe(true);
    expect(isScheduleShortcut({ ...chord, metaKey: false })).toBe(false);
    expect(isScheduleShortcut({ ...chord, shiftKey: false })).toBe(false);
  });
});
