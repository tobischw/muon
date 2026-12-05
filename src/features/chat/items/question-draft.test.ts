import { describe, expect, it } from "vitest";
import type { Question } from "@/lib/protocol";
import { EMPTY_CHOICE, isAnswered, nextUnanswered, pageAfterPick, pickOption, toAnswer, type Choice } from "./question-draft";

const single: Question = {
  question: "Which database?",
  header: "DB",
  multiSelect: false,
  options: [{ label: "Postgres", description: null }, { label: "SQLite", description: null }],
};
const multi: Question = { ...single, question: "Which features?", multiSelect: true };
const answered: Choice = { selected: ["Postgres"], otherOn: false, other: "" };

describe("pickOption", () => {
  it("replaces the choice for a single-choice question, and Other clears it", () => {
    const picked = pickOption(EMPTY_CHOICE, single, 1);
    expect(picked.selected).toEqual(["SQLite"]);
    expect(pickOption(picked, single, 2)).toEqual({ selected: [], otherOn: true, other: "" });
  });

  it("toggles options for a multi-choice question", () => {
    const both = pickOption(pickOption(EMPTY_CHOICE, multi, 0), multi, 1);
    expect(both.selected).toEqual(["Postgres", "SQLite"]);
    expect(pickOption(both, multi, 0).selected).toEqual(["SQLite"]);
  });
});

describe("answers", () => {
  it("counts Other only once it has text", () => {
    expect(isAnswered({ selected: [], otherOn: true, other: "  " })).toBe(false);
    expect(isAnswered({ selected: [], otherOn: true, other: "MySQL" })).toBe(true);
  });

  it("lists picks in the order they were offered", () => {
    expect(toAnswer(multi, { selected: ["SQLite", "Postgres"], otherOn: false, other: "" }).selected).toEqual(["Postgres", "SQLite"]);
  });
});

describe("paging", () => {
  it("finds the next open question, wrapping around", () => {
    expect(nextUnanswered([EMPTY_CHOICE, answered, EMPTY_CHOICE], 0)).toBe(2);
    expect(nextUnanswered([EMPTY_CHOICE, answered, answered], 2)).toBe(0);
    expect(nextUnanswered([answered, answered], 0)).toBeNull();
  });

  it("moves on after a single-choice pick, but not after a multi-choice pick or Other", () => {
    // The choices as they are after the pick on page 0.
    const choices = [answered, EMPTY_CHOICE, EMPTY_CHOICE];
    expect(pageAfterPick(single, choices, 0, 0)).toBe(1);
    expect(pageAfterPick(multi, choices, 0, 0)).toBe(0);
    expect(pageAfterPick(single, choices, 0, single.options.length)).toBe(0);
    // The last open question answered: stays, ready to submit.
    expect(pageAfterPick(single, [answered, answered], 1, 0)).toBe(1);
  });
});
