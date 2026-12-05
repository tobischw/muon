import { describe, expect, it } from "vitest";
import { clampWidth } from "./sidebar-width";

const limits = { min: 180, max: 400, initial: 224 };

describe("clampWidth", () => {
  it("keeps the width within the limits, in whole pixels", () => {
    expect(clampWidth(10, limits)).toBe(180);
    expect(clampWidth(5000, limits)).toBe(400);
    expect(clampWidth(250.6, limits)).toBe(251);
  });

  it("gives the initial width when none is saved or the saved one is not a number", () => {
    expect(clampWidth(undefined, limits)).toBe(224);
    expect(clampWidth(Number.NaN, limits)).toBe(224);
  });
});
