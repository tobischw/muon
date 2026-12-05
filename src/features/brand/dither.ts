// Ordered (Bayer) dithering of a continuous picture into a few flat colors. Pure, so the
// in-app art and the icon generator in tools/brand share it; imports carry `.ts` for plain Node.
import type { Rgb } from "./palette.ts";

/** What a picture shows at one point: how much ink and how much accent, each 0–1. */
export interface Sample {
  tone: number;
  accent: number;
}

/** A picture as a function of position. x runs -1 (left) to 1 (right), y -1 (top) to 1 (bottom). */
export type Field = (x: number, y: number) => Sample;

export const NOTHING: Sample = { tone: 0, accent: 0 };

/** The Bayer matrix of side 2^order, as row-major thresholds evenly spread over (0, 1). */
export function bayerMatrix(order: number): Float32Array {
  let side = 1;
  let ranks = [0];
  for (let step = 0; step < order; step++) {
    const next = new Array<number>(side * 2 * side * 2);
    for (let y = 0; y < side; y++) {
      for (let x = 0; x < side; x++) {
        const r = ranks[y * side + x] * 4;
        const at = (dx: number, dy: number) => (y + dy * side) * side * 2 + x + dx * side;
        next[at(0, 0)] = r;
        next[at(1, 0)] = r + 2;
        next[at(0, 1)] = r + 3;
        next[at(1, 1)] = r + 1;
      }
    }
    side *= 2;
    ranks = next;
  }
  const cells = side * side;
  return Float32Array.from(ranks, (r) => (r + 0.5) / cells);
}

export const BAYER_8 = bayerMatrix(3);

export interface DitherGrid {
  width: number;
  height: number;
  /** Ink colors available, faintest first. */
  levels: number;
  /** A square Bayer matrix; defaults to 8×8. */
  matrix?: Float32Array;
}

/**
 * Samples `field` at each cell's center and dithers it to palette indices:
 * 0 is empty, 1…levels are the ink ramp, and levels + 1 is the accent.
 */
export function ditherField(field: Field, { width, height, levels, matrix = BAYER_8 }: DitherGrid): Uint8Array {
  const side = Math.round(Math.sqrt(matrix.length));
  const accent = levels + 1;
  const out = new Uint8Array(width * height);
  for (let y = 0; y < height; y++) {
    const v = ((y + 0.5) / height) * 2 - 1;
    for (let x = 0; x < width; x++) {
      const u = ((x + 0.5) / width) * 2 - 1;
      const threshold = matrix[(y % side) * side + (x % side)];
      const sample = field(u, v);
      if (sample.accent > threshold) {
        out[y * width + x] = accent;
        continue;
      }
      const scaled = clamp01(sample.tone) * levels;
      const base = Math.floor(scaled);
      out[y * width + x] = Math.min(levels, base + (scaled - base > threshold ? 1 : 0));
    }
  }
  return out;
}

/** The colors for a ramp's palette indices: index i ≥ 1 is `colors[i - 1]`. */
export function paletteColors(ink: readonly Rgb[], accent: Rgb): Rgb[] {
  return [...ink, accent];
}

/** Writes dithered indices into RGBA pixels; index 0 is transparent. */
export function paint(indices: Uint8Array, colors: readonly Rgb[], rgba: Uint8ClampedArray | Uint8Array): void {
  for (let i = 0; i < indices.length; i++) {
    const index = indices[i];
    const o = i * 4;
    if (index === 0) {
      rgba[o + 3] = 0;
      continue;
    }
    const [r, g, b] = colors[index - 1];
    rgba[o] = r;
    rgba[o + 1] = g;
    rgba[o + 2] = b;
    rgba[o + 3] = 255;
  }
}

export function clamp01(n: number): number {
  return n < 0 ? 0 : n > 1 ? 1 : n;
}
