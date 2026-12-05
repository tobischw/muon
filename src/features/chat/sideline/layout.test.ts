import { describe, expect, it } from "vitest";
import { markerPositions, scrollPerTrackPixel, scrollTopFor, TRACK_INSET, viewportBand } from "./layout";

// A 216px track leaves 200px between the insets.
const TRACK = 200 + TRACK_INSET * 2;

describe("markerPositions", () => {
  it("places markers proportionally to their offset in the transcript", () => {
    const offsets = new Map([
      ["a", 0],
      ["b", 500],
      ["c", 1000],
    ]);
    expect(markerPositions(["a", "b", "c"], offsets, 1000, TRACK)).toEqual([TRACK_INSET, TRACK_INSET + 100, TRACK_INSET + 200]);
  });

  it("spaces markers evenly before anything is measured", () => {
    expect(markerPositions(["a", "b"], new Map(), 0, TRACK)).toEqual([TRACK_INSET + 50, TRACK_INSET + 150]);
  });

  it("puts an unmeasured marker where the previous one is", () => {
    expect(markerPositions(["a", "b"], new Map([["a", 250]]), 1000, TRACK)).toEqual([TRACK_INSET + 50, TRACK_INSET + 50]);
  });
});

describe("viewportBand", () => {
  it("covers the visible share of the transcript", () => {
    expect(viewportBand(500, 250, 1000, TRACK)).toEqual({ top: TRACK_INSET + 100, height: 50 });
  });

  it("is absent when everything fits", () => {
    expect(viewportBand(0, 800, 800, TRACK)).toBeNull();
  });

  it("keeps a minimum height and stays inside the track", () => {
    const band = viewportBand(99_000, 100, 100_000, TRACK);
    expect(band?.height).toBe(14);
    expect(band!.top + band!.height).toBeLessThanOrEqual(TRACK - TRACK_INSET);
  });
});

describe("scrolling from the track", () => {
  it("centers the viewport on a track position, clamped to the scroll range", () => {
    expect(scrollTopFor(TRACK_INSET + 100, 200, 1000, TRACK)).toBe(400);
    expect(scrollTopFor(0, 200, 1000, TRACK)).toBe(0);
    expect(scrollTopFor(TRACK, 200, 1000, TRACK)).toBe(800);
  });

  it("converts band drags into transcript pixels", () => {
    expect(scrollPerTrackPixel(1000, TRACK)).toBe(5);
  });
});
