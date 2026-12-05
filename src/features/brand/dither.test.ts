import { describe, expect, it } from "vitest";
import { bayerMatrix, ditherField, paint, type Field } from "./dither";
import { BRAND_RAMPS, hexToRgb } from "./palette";
import { checkpointScene, horizonScene, parallelScene, threadsScene, worktreeScene } from "./pillar-scenes";
import { connectScene, folderScene, gaugeScene, orbScene } from "./scenes";

const LEVELS = 5;
const grid = { width: 32, height: 32, levels: LEVELS };
const flat = (tone: number, accent = 0): Field => () => ({ tone, accent });

describe("bayerMatrix", () => {
  it("spreads one threshold per cell evenly over (0, 1)", () => {
    for (const order of [1, 2, 3]) {
      const thresholds = [...bayerMatrix(order)].sort((a, b) => a - b);
      const cells = thresholds.length;
      expect(cells).toBe(4 ** order);
      thresholds.forEach((t, i) => expect(t).toBeCloseTo((i + 0.5) / cells));
    }
  });

  it("starts from the classic 2×2 pattern", () => {
    expect([...bayerMatrix(1)].map((t) => t * 4 - 0.5)).toEqual([0, 2, 3, 1]);
  });
});

describe("ditherField", () => {
  it("is deterministic", () => {
    const scene = orbScene(1.5);
    expect(ditherField(scene, grid)).toEqual(ditherField(scene, grid));
  });

  it("only uses palette indices: empty, the ink ramp and the accent", () => {
    const scenes = [orbScene, connectScene, gaugeScene, folderScene, threadsScene, parallelScene, worktreeScene, checkpointScene, horizonScene];
    for (const scene of scenes) {
      for (const index of ditherField(scene(0.7), grid)) {
        expect(index).toBeGreaterThanOrEqual(0);
        expect(index).toBeLessThanOrEqual(LEVELS + 1);
      }
    }
  });

  it("leaves nothing empty and fills everything solid", () => {
    expect(ditherField(flat(0), grid).every((i) => i === 0)).toBe(true);
    expect(ditherField(flat(1), grid).every((i) => i === LEVELS)).toBe(true);
    expect(ditherField(flat(0.3, 1), grid).every((i) => i === LEVELS + 1)).toBe(true);
  });

  it("keeps the average tone of a flat field", () => {
    for (const tone of [0.1, 0.37, 0.5, 0.82]) {
      const indices = ditherField(flat(tone), grid);
      const mean = indices.reduce((sum, i) => sum + i, 0) / indices.length / LEVELS;
      expect(mean).toBeCloseTo(tone, 1);
    }
  });

  it("mixes only the two ramp steps around a tone", () => {
    const used = new Set(ditherField(flat(0.5), grid));
    expect([...used].sort()).toEqual([2, 3]);
  });
});

describe("paint", () => {
  it("draws palette colors and leaves empty cells transparent", () => {
    const ramp = BRAND_RAMPS.dark;
    const colors = [...ramp.ink.map(hexToRgb), hexToRgb(ramp.accent)];
    const rgba = new Uint8Array(3 * 4);
    paint(Uint8Array.from([0, 1, LEVELS + 1]), colors, rgba);
    expect(rgba[3]).toBe(0);
    expect([...rgba.slice(4, 8)]).toEqual([...hexToRgb(ramp.ink[0]), 255]);
    expect([...rgba.slice(8, 12)]).toEqual([...hexToRgb(ramp.accent), 255]);
  });
});
