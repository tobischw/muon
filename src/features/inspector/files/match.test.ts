import { describe, expect, it } from "vitest";
import { hitPreview, matchTarget } from "./match";

describe("matchTarget", () => {
  it("finds literal matches case-insensitively by default", () => {
    expect(matchTarget("const Foo = 1", 3, "foo", { regex: false, caseSensitive: false })).toEqual({
      line: 3,
      startColumn: 7,
      endColumn: 10,
    });
  });

  it("escapes literal queries and honors regex mode", () => {
    expect(matchTarget("a.b axb", 1, "a.b", { regex: false, caseSensitive: true }).startColumn).toBe(1);
    expect(matchTarget("xx axb", 1, "a.b", { regex: true, caseSensitive: true }).startColumn).toBe(4);
  });

  it("falls back to the line for invalid patterns", () => {
    expect(matchTarget("abc", 9, "(", { regex: true, caseSensitive: false })).toEqual({ line: 9 });
  });
});

describe("hitPreview", () => {
  it("drops the indent and marks the match", () => {
    expect(hitPreview("    const Foo = 1", { line: 1, startColumn: 11, endColumn: 14 })).toEqual({
      text: "const Foo = 1",
      ranges: [{ start: 6, end: 9 }],
    });
  });

  it("cuts long context before the match", () => {
    const line = `${"x".repeat(40)}needle`;
    const preview = hitPreview(line, { line: 1, startColumn: 41, endColumn: 47 });
    expect(preview.text).toBe(`…${"x".repeat(24)}needle`);
    expect(preview.text.slice(preview.ranges[0].start, preview.ranges[0].end)).toBe("needle");
  });

  it("shows the trimmed line when the match can't be placed", () => {
    expect(hitPreview("  abc  ", { line: 1 })).toEqual({ text: "abc", ranges: [] });
  });
});
