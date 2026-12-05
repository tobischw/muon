import { describe, expect, it } from "vitest";
import { nextIndex } from "./roving";

const all = [true, true, true];

describe("nextIndex", () => {
  it("moves down and up, wrapping", () => {
    expect(nextIndex(0, "ArrowDown", all)).toBe(1);
    expect(nextIndex(2, "ArrowDown", all)).toBe(0);
    expect(nextIndex(0, "ArrowUp", all)).toBe(2);
  });

  it("starts from the ends when nothing is focused", () => {
    expect(nextIndex(-1, "ArrowDown", all)).toBe(0);
    expect(nextIndex(-1, "ArrowUp", all)).toBe(2);
  });

  it("jumps to the first and last enabled items", () => {
    expect(nextIndex(1, "Home", [false, true, true])).toBe(1);
    expect(nextIndex(0, "End", [true, true, false])).toBe(1);
  });

  it("skips disabled items", () => {
    expect(nextIndex(0, "ArrowDown", [true, false, true])).toBe(2);
    expect(nextIndex(2, "ArrowUp", [true, false, true])).toBe(0);
  });

  it("returns null when every item is disabled", () => {
    expect(nextIndex(0, "ArrowDown", [false, false])).toBeNull();
    expect(nextIndex(-1, "Home", [])).toBeNull();
  });
});
