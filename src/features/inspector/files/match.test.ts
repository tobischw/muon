import { describe, expect, it } from "vitest";
import { matchTarget } from "./match";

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
