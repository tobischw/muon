// Mika's avatar: a dithered purple bust on a round, near-black badge, with one green spark.
// 64×64 and a few KB, since Muon embeds agent icons as data: URLs.
// Usage: node tools/mika/avatar.ts  (writes tools/mika/avatar.png)
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { ditherField, NOTHING, type Field } from "../../src/features/brand/dither.ts";
import { BRAND_RAMPS, hexToRgb, ICON_TILE, type Rgb } from "../../src/features/brand/palette.ts";
import { sphereShade } from "../../src/features/brand/shapes.ts";
import { createImage, encodePng, type Image } from "../brand/png.ts";

const SIZE = 64;
/** Dither cells across the avatar: 2 px each, coarse enough to read as the brand's dither at this size. */
const CELLS = 32;
/** The badge's radius, as a fraction of half the canvas; the rest is antialiased edge. */
const BADGE = 0.97;

const RAMP = BRAND_RAMPS.dark;
const COLORS: Rgb[] = [...RAMP.ink.map(hexToRgb), hexToRgb(RAMP.accent)];
const TOP = hexToRgb(ICON_TILE.top);
const BOTTOM = hexToRgb(ICON_TILE.bottom);

/** A head and shoulders, lit from the upper left, and a small spark beside the head. */
const bust: Field = (x, y) => {
  if (Math.hypot(x - 0.5, y + 0.5) < 0.085) return { tone: 0, accent: 1 };
  const head = sphereShade(x, y, 0, -0.17, 0.37);
  if (head >= 0) return { tone: 0.12 + 0.88 * head, accent: 0 };
  // Shoulders: a wide, low sphere cut off by the badge.
  const body = sphereShade(x * 0.76, y, 0, 0.98, 0.62);
  if (body >= 0) return { tone: 0.08 + 0.8 * body, accent: 0 };
  return NOTHING;
};

export function renderAvatar(): Image {
  const art = ditherField(bust, { width: CELLS, height: CELLS, levels: RAMP.ink.length });
  const cell = SIZE / CELLS;
  const half = SIZE / 2;
  const image = createImage(SIZE, SIZE);
  for (let y = 0; y < SIZE; y++) {
    for (let x = 0; x < SIZE; x++) {
      const coverage = badgeCoverage(x, y, half);
      if (coverage <= 0) continue;
      const index = art[Math.floor(y / cell) * CELLS + Math.floor(x / cell)];
      const color = index > 0 ? COLORS[index - 1] : mix(TOP, BOTTOM, y / SIZE);
      const o = (y * SIZE + x) * 4;
      image.rgba.set([...color.map(Math.round), Math.round(coverage * 255)], o);
    }
  }
  return image;
}

/** How much of pixel (x, y) the round badge covers, from a 4×4 supersample. */
function badgeCoverage(x: number, y: number, half: number): number {
  const radius = half * BADGE;
  let inside = 0;
  for (let sy = 0; sy < 4; sy++) {
    for (let sx = 0; sx < 4; sx++) {
      if (Math.hypot(x + (sx + 0.5) / 4 - half, y + (sy + 0.5) / 4 - half) < radius) inside++;
    }
  }
  return inside / 16;
}

function mix(a: Rgb, b: Rgb, t: number): Rgb {
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
}

if (import.meta.main) {
  const out = join(import.meta.dirname, "avatar.png");
  const png = encodePng(renderAvatar());
  writeFileSync(out, png);
  console.log(`${out}  ${png.length} bytes`);
}
