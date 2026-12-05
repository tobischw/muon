import { beforeEach, describe, expect, it } from "vitest";
import {
  clearScrollPositions,
  PINNED_PX,
  recallScrollPosition,
  rememberScrollPosition,
  scrollPositionOf,
  targetScrollTop,
  wasScrollReset,
} from "./scroll-position";

describe("scrollPositionOf", () => {
  it("marks positions within PINNED_PX of the bottom as pinned", () => {
    expect(scrollPositionOf(500, 500)).toEqual({ pinned: true });
    expect(scrollPositionOf(500 - PINNED_PX + 1, 500)).toEqual({ pinned: true });
    expect(scrollPositionOf(0, 0)).toEqual({ pinned: true });
  });

  it("records the scroll offset when scrolled up above the threshold", () => {
    expect(scrollPositionOf(500 - PINNED_PX, 500)).toEqual({ pinned: false, scrollTop: 500 - PINNED_PX });
    expect(scrollPositionOf(120, 800)).toEqual({ pinned: false, scrollTop: 120 });
    expect(scrollPositionOf(0, 800)).toEqual({ pinned: false, scrollTop: 0 });
  });
});

describe("targetScrollTop", () => {
  it("targets the bottom when pinned", () => {
    expect(targetScrollTop({ pinned: true }, 900)).toBe(900);
    expect(targetScrollTop({ pinned: true }, 0)).toBe(0);
  });

  it("targets the saved offset clamped to the container bottom when unpinned", () => {
    expect(targetScrollTop({ pinned: false, scrollTop: 300 }, 900)).toBe(300);
    expect(targetScrollTop({ pinned: false, scrollTop: 1200 }, 900)).toBe(900);
    expect(targetScrollTop({ pinned: false, scrollTop: 0 }, 900)).toBe(0);
  });
});

describe("wasScrollReset", () => {
  it("detects a silent reset to 0 after the view had scrolled down", () => {
    expect(wasScrollReset(0, 400, 900)).toBe(true);
  });

  it("is false when the view was already at 0, still scrolled, or cannot scroll", () => {
    expect(wasScrollReset(0, 0, 900)).toBe(false);
    expect(wasScrollReset(400, 400, 900)).toBe(false);
    expect(wasScrollReset(0, 400, 0)).toBe(false);
  });
});

describe("rememberScrollPosition / recallScrollPosition", () => {
  beforeEach(() => clearScrollPositions());

  it("defaults to pinned when nothing is saved or scope is undefined", () => {
    expect(recallScrollPosition("a1")).toEqual({ pinned: true });
    expect(recallScrollPosition(undefined)).toEqual({ pinned: true });
  });

  it("recalls the last saved position per scope", () => {
    rememberScrollPosition("a1", { pinned: false, scrollTop: 240 });
    rememberScrollPosition("a2", { pinned: true });
    expect(recallScrollPosition("a1")).toEqual({ pinned: false, scrollTop: 240 });
    expect(recallScrollPosition("a2")).toEqual({ pinned: true });
  });
});
