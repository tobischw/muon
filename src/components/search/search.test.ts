import { describe, expect, it } from "vitest";
import { highlightRanges, highlightSegments, matchCountLabel, matchesQuery, queryWords, searchKeyAction, stepIndex } from "./search";

describe("queryWords", () => {
  it("splits on whitespace and lowercases", () => {
    expect(queryWords("  Fix  LOGIN\tbug ")).toEqual(["fix", "login", "bug"]);
    expect(queryWords("   ")).toEqual([]);
  });
});

describe("matchesQuery", () => {
  it("needs every word, in any order, ignoring case", () => {
    expect(matchesQuery("npm run dev", "")).toBe(true);
    expect(matchesQuery("npm run dev", "DEV npm")).toBe(true);
    expect(matchesQuery("npm run dev", "dev build")).toBe(false);
  });
});

describe("highlightRanges", () => {
  it("finds every occurrence of every word", () => {
    expect(highlightRanges("dev server dev", "dev")).toEqual([
      { start: 0, end: 3 },
      { start: 11, end: 14 },
    ]);
  });

  it("ignores case and merges overlapping words", () => {
    expect(highlightRanges("Webhook", "web hook bho")).toEqual([{ start: 0, end: 7 }]);
  });

  it("has nothing to highlight for an empty query or no match", () => {
    expect(highlightRanges("anything", "")).toEqual([]);
    expect(highlightRanges("anything", "zzz")).toEqual([]);
  });
});

describe("highlightSegments", () => {
  it("cuts text into plain and matched runs", () => {
    expect(highlightSegments("npm run dev", [{ start: 4, end: 7 }])).toEqual([
      { text: "npm ", match: false },
      { text: "run", match: true },
      { text: " dev", match: false },
    ]);
  });

  it("returns the text whole without ranges, and clips ranges past the end", () => {
    expect(highlightSegments("abc", [])).toEqual([{ text: "abc", match: false }]);
    expect(highlightSegments("abc", [{ start: 2, end: 9 }])).toEqual([
      { text: "ab", match: false },
      { text: "c", match: true },
    ]);
    expect(highlightSegments("", [{ start: 0, end: 1 }])).toEqual([]);
  });
});

describe("searchKeyAction", () => {
  it("clears on the first Escape and leaves on the next", () => {
    expect(searchKeyAction("Escape", false, true)).toBe("clear");
    expect(searchKeyAction("Escape", false, false)).toBe("leave");
  });

  it("moves into the results on ↓ and steps through matches on Enter", () => {
    expect(searchKeyAction("ArrowDown", false, false)).toBe("results");
    expect(searchKeyAction("Enter", false, true)).toBe("next");
    expect(searchKeyAction("Enter", true, true)).toBe("previous");
    expect(searchKeyAction("a", false, true)).toBeNull();
  });
});

describe("matchCountLabel", () => {
  it("reads as a number, or No matches", () => {
    expect(matchCountLabel(0)).toBe("No matches");
    expect(matchCountLabel(12)).toBe("12");
    expect(matchCountLabel(1280)).toBe("1,280");
  });
});

describe("stepIndex", () => {
  it("moves down to the last row and up past the first", () => {
    expect(stepIndex(0, "ArrowDown", 3)).toBe(1);
    expect(stepIndex(2, "ArrowDown", 3)).toBe(2);
    expect(stepIndex(1, "ArrowUp", 3)).toBe(0);
    expect(stepIndex(0, "ArrowUp", 3)).toBe(-1);
  });
});
