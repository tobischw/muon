import { describe, expect, it } from "vitest";
import { pinChanges } from "./thread-pins";

describe("pinChanges", () => {
  it("names the threads pinned and unpinned since last time", () => {
    expect(pinChanges(new Set(["a", "b"]), new Set(["b", "c"]))).toEqual({ pinned: ["c"], unpinned: ["a"] });
  });

  it("is empty when nothing changed", () => {
    expect(pinChanges(new Set(["a"]), new Set(["a"]))).toEqual({ pinned: [], unpinned: [] });
  });
});
