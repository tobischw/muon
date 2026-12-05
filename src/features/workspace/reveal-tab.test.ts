import { describe, expect, it } from "vitest";
import { revealOffset } from "./reveal-tab";

// A 300px viewport scrolled to 100 shows 100..400.
describe("revealOffset", () => {
  it("leaves a visible tab alone", () => {
    expect(revealOffset(150, 80, 100, 300)).toBeNull();
    expect(revealOffset(100, 300, 100, 300)).toBeNull();
  });

  it("scrolls back to a tab cut off on the left", () => {
    expect(revealOffset(60, 80, 100, 300)).toBe(60);
  });

  it("scrolls forward just enough for a tab past the right edge", () => {
    expect(revealOffset(500, 80, 100, 300)).toBe(280);
    expect(revealOffset(350, 80, 100, 300)).toBe(130);
  });

  it("aligns a tab wider than the viewport to its start", () => {
    expect(revealOffset(500, 400, 100, 300)).toBe(500);
  });
});
