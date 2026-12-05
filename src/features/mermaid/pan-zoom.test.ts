import { describe, expect, it } from "vitest";
import { INITIAL_VIEW, isInitialView, panBy, wheelFactor, zoomAt } from "./pan-zoom";

describe("zoomAt", () => {
  it("keeps the point under the pointer in place", () => {
    const point = { x: 100, y: 50 };
    const view = zoomAt(INITIAL_VIEW, 2, point);
    expect(view).toEqual({ x: -100, y: -50, scale: 2 });
    // The content point that was under the pointer maps back to the same spot.
    expect(100 * view.scale + view.x).toBe(point.x);
  });

  it("clamps the scale", () => {
    expect(zoomAt(INITIAL_VIEW, 1000, { x: 0, y: 0 }).scale).toBe(8);
    expect(zoomAt(INITIAL_VIEW, 0.001, { x: 0, y: 0 }).scale).toBe(0.2);
  });
});

describe("pan and wheel", () => {
  it("pans by the pointer's travel", () => {
    expect(panBy({ x: 1, y: 2, scale: 3 }, 10, -5)).toEqual({ x: 11, y: -3, scale: 3 });
  });

  it("zooms in on wheel up, out on wheel down", () => {
    expect(wheelFactor(-100)).toBeGreaterThan(1);
    expect(wheelFactor(100)).toBeLessThan(1);
    expect(wheelFactor(0)).toBe(1);
  });

  it("knows the initial view", () => {
    expect(isInitialView(INITIAL_VIEW)).toBe(true);
    expect(isInitialView(panBy(INITIAL_VIEW, 1, 0))).toBe(false);
  });
});
