// The app icon: a near-black squircle tile on Apple's 1024 grid, with the dithered muon orb. The
// site's favicons use the same art in frames of their own (generate-site.ts).
import { ditherField, type Field } from "../../src/features/brand/dither.ts";
import { BRAND_RAMPS, hexToRgb, ICON_TILE, type Rgb } from "../../src/features/brand/palette.ts";
import { orbScene } from "../../src/features/brand/scenes.ts";
import { roundRectDistance, smoothstep } from "../../src/features/brand/shapes.ts";
import { createImage, type Image } from "./png.ts";

/** The canvas side, in the units frames are measured in. */
const CANVAS = 1024;

/** Where the tile sits on the canvas, centered, in 1024ths. */
export interface Frame {
  tile: number;
  radius: number;
  shadow: boolean;
}

/** Apple's macOS icon grid: the tile is inset 100 and 824 wide, with ~185 corners, over a soft shadow. */
export const MACOS_FRAME: Frame = { tile: 824, radius: 185, shadow: true };
/** Edge to edge with the same rounding, for favicons and web app icons, which nothing masks. */
export const ROUNDED_FRAME: Frame = { tile: 1024, radius: 230, shadow: false };
/** Square, for iOS home screens, which round the corners themselves. */
export const SQUARE_FRAME: Frame = { tile: 1024, radius: 0, shadow: false };

/** Dither cells across the whole canvas. Fixed, so each size ≥ 128 gets whole-pixel cells. */
const CELLS = 128;

/** How much of the canvas half-width one scene unit spans: larger at small sizes, where detail can't carry the mark. */
const ART_SCALE = { large: 0.68, small: 0.8 } as const;

/** Sizes at or below this get the larger, glow-free mark. */
const SMALL_SIZE = 32;

const RAMP = BRAND_RAMPS.dark;
const COLORS: Rgb[] = [...RAMP.ink.map(hexToRgb), hexToRgb(RAMP.accent)];
const TILE_TOP = hexToRgb(ICON_TILE.top);
const TILE_BOTTOM = hexToRgb(ICON_TILE.bottom);
/** A dithered glow behind the orb, one step above the tile so it reads as texture, not dots. */
const GLOW = mix(TILE_TOP, COLORS[0], 0.45);

const orb = orbScene(0);

function artField(scale: number): Field {
  return (x, y) => orb(x / scale, y / scale);
}

const glowField: Field = (x, y) => ({ tone: 0.6 * smoothstep(0.78, 0.1, Math.hypot(x, y + 0.04)), accent: 0 });

/**
 * Renders the icon at `size` pixels. Multiples of 128 get crisp, whole-pixel dither cells; other sizes
 * are rendered at 1024 or more and averaged down, where the dither blends into smooth shading.
 */
export function renderIcon(size: number, frame: Frame = MACOS_FRAME): Image {
  const small = size <= SMALL_SIZE;
  if (!small && size % CELLS === 0) return renderTile(size, frame, ART_SCALE.large, true);
  const factor = Math.ceil(CANVAS / size);
  return downsample(renderTile(size * factor, frame, small ? ART_SCALE.small : ART_SCALE.large, !small), size);
}

function renderTile(size: number, frame: Frame, artScale: number, glowing: boolean): Image {
  const cell = size / CELLS;
  // The art keeps its place on the tile, so a larger tile gets larger art.
  const grow = frame.tile / MACOS_FRAME.tile;
  const grid = { width: CELLS, height: CELLS, levels: RAMP.ink.length };
  const art = ditherField(artField(artScale * grow), grid);
  const glow = glowing ? ditherField((x, y) => glowField(x / grow, y / grow), { ...grid, levels: 1 }) : null;
  const unit = size / CANVAS;
  const half = (frame.tile / 2) * unit;
  const center = size / 2;
  const radius = frame.radius * unit;
  const image = createImage(size, size);

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const coverage = tileCoverage(x, y, center, half, radius);
      const shadow = frame.shadow && coverage < 1 ? shadowAlpha(x, y, center, half, radius, unit) : 0;
      const at = Math.floor(y / cell) * CELLS + Math.floor(x / cell);
      const color =
        art[at] > 0 ? COLORS[art[at] - 1] : glow?.[at] ? GLOW : mix(TILE_TOP, TILE_BOTTOM, (y - center + half) / (half * 2));
      // The tile over its shadow, both over transparency.
      const alpha = coverage + shadow * (1 - coverage);
      const o = (y * size + x) * 4;
      if (alpha <= 0) continue;
      for (let c = 0; c < 3; c++) image.rgba[o + c] = Math.round((color[c] * coverage) / alpha);
      image.rgba[o + 3] = Math.round(alpha * 255);
    }
  }
  return image;
}

/** How much of pixel (x, y) the tile covers, from a 4×4 supersample near the edge. */
function tileCoverage(x: number, y: number, center: number, half: number, radius: number): number {
  const d = roundRectDistance(x + 0.5, y + 0.5, center, center, half, half, radius);
  if (d < -1) return 1;
  if (d > 1) return 0;
  let inside = 0;
  for (let sy = 0; sy < 4; sy++) {
    for (let sx = 0; sx < 4; sx++) {
      if (roundRectDistance(x + (sx + 0.5) / 4, y + (sy + 0.5) / 4, center, center, half, half, radius) < 0) inside++;
    }
  }
  return inside / 16;
}

/** Apple's template shadow: soft, a little below the tile. */
function shadowAlpha(x: number, y: number, center: number, half: number, radius: number, unit: number): number {
  const d = roundRectDistance(x + 0.5, y + 0.5 - 12 * unit, center, center, half, half, radius);
  return 0.25 * smoothstep(28 * unit, -4 * unit, d);
}

function mix(a: Rgb, b: Rgb, t: number): Rgb {
  const k = Math.min(1, Math.max(0, t));
  return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
}

/** Box-filters `src` down to `size` (a whole fraction of its width), averaging in premultiplied alpha. */
function downsample(src: Image, size: number): Image {
  const factor = src.width / size;
  const out = createImage(size, size);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const sum = [0, 0, 0, 0];
      for (let sy = 0; sy < factor; sy++) {
        for (let sx = 0; sx < factor; sx++) {
          const o = ((y * factor + sy) * src.width + x * factor + sx) * 4;
          const a = src.rgba[o + 3];
          for (let c = 0; c < 3; c++) sum[c] += src.rgba[o + c] * a;
          sum[3] += a;
        }
      }
      const o = (y * size + x) * 4;
      if (sum[3] === 0) continue;
      for (let c = 0; c < 3; c++) out.rgba[o + c] = Math.round(sum[c] / sum[3]);
      out.rgba[o + 3] = Math.round(sum[3] / (factor * factor));
    }
  }
  return out;
}
