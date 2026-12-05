// The DMG window's background: the landing page's horizon, with the muon flying from the app to
// Applications. The muon's path and trail are the "drag here" arrow, so the window needs no text.
import { ditherField, type Field } from "../../src/features/brand/dither.ts";
import { BRAND_RAMPS, hexToRgb, ICON_TILE, type Rgb } from "../../src/features/brand/palette.ts";
import { angleBehind, ellipseDistance, particle, smoothstep } from "../../src/features/brand/shapes.ts";
import { createImage, type Image } from "./png.ts";

/**
 * The window and icon centers, in points. Keep them equal to bundle.macOS.dmg in tauri.conf.json.
 * Tauri's bundler draws icons at 128 points with 16-point labels.
 */
export const DMG_LAYOUT = {
  window: { width: 660, height: 400 },
  app: { x: 170, y: 180 },
  applications: { x: 490, y: 180 },
} as const;

/** Points per dither cell. 660 × 400 divides into 165 × 100 cells. */
const CELL = 4;

const RAMP = BRAND_RAMPS.dark;
const LEVELS = RAMP.ink.length;
const COLORS: Rgb[] = [...RAMP.ink.map(hexToRgb), hexToRgb(RAMP.accent)];
const SKY_TOP = hexToRgb(ICON_TILE.top);
const SKY_BOTTOM = hexToRgb(ICON_TILE.bottom);

/** One ink level as a tone that dithers to that flat color, with no pattern. */
const flat = (level: number) => level / LEVELS;

/**
 * The planet's surface. Finder draws labels black in light mode and white in dark mode, so the band
 * under the labels is flat mid violet (ink level 3), which reads at about 4:1 or better with either.
 */
const PLANET = { top: 232, radius: 2000, rim: 4, labelsEnd: 284 } as const;

/** The muon's path: the upper half of an ellipse whose ends hide behind the two icons, like a hop between them. */
const PATH = { cx: 330, cy: 190, a: 180, b: 100, halfWidth: 2.3 } as const;
/** Where the muon is on its path (radians; π is the far left, 0 the far right), and how far its trail reaches back. */
const MUON = { at: 0.9, radius: 8, trail: 1.4 } as const;

/** Four-point stars, hand placed to stay clear of the icons. */
const TWINKLES: ReadonlyArray<{ x: number; y: number; arm: number }> = [
  { x: 74, y: 62, arm: 2 },
  { x: 588, y: 96, arm: 2 },
  { x: 406, y: 48, arm: 1 },
  { x: 222, y: 34, arm: 1 },
];

function surfaceY(x: number): number {
  const dx = x - DMG_LAYOUT.window.width / 2;
  return PLANET.top + PLANET.radius - Math.sqrt(PLANET.radius * PLANET.radius - dx * dx);
}

function planetTone(depth: number): number {
  if (depth < PLANET.rim) return flat(5);
  if (depth < PLANET.rim * 2) return flat(4);
  const labelsDepth = PLANET.labelsEnd - PLANET.top;
  if (depth < labelsDepth) return flat(3);
  // Below the labels the surface darkens toward the window's bottom edge.
  const fade = smoothstep(labelsDepth, labelsDepth + 64, depth);
  return flat(3) - fade * (flat(3) - flat(1));
}

function pathSample(x: number, y: number): { tone: number; accent: number } | null {
  const { distance, angle } = ellipseDistance(x - PATH.cx, y - PATH.cy, PATH.a, PATH.b);
  // Only the upper half: Finder flips y, so the upper half has negative sine.
  if (distance > PATH.halfWidth || angle > 0) return null;
  const along = -angle;
  const behind = angleBehind(along, MUON.at);
  const trail = behind < MUON.trail ? Math.pow(1 - behind / MUON.trail, 1.4) : 0;
  return { tone: flat(2), accent: 0.95 * trail };
}

function twinkle(x: number, y: number): number {
  for (const star of TWINKLES) {
    const dx = Math.round((x - star.x) / CELL);
    const dy = Math.round((y - star.y) / CELL);
    if (dx === 0 && dy === 0) return flat(5);
    if ((dx === 0 && Math.abs(dy) <= star.arm) || (dy === 0 && Math.abs(dx) <= star.arm)) return flat(3);
  }
  return 0;
}

/**
 * A lilac outline with a soft glow around the app icon. The icon's tile is dark like the sky, so
 * without it the icon's edge is hard to see. The tile fills 824 of the icon's 1024 units (icon.ts).
 */
const APP_TILE = { half: 64 * (824 / 1024), corner: 23 } as const;
const APP_FRAME = { gap: 2, line: 4, glow: 16 } as const;

function appFrame(x: number, y: number): number {
  const qx = Math.abs(x - DMG_LAYOUT.app.x) - APP_TILE.half + APP_TILE.corner;
  const qy = Math.abs(y - DMG_LAYOUT.app.y) - APP_TILE.half + APP_TILE.corner;
  const outside = Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - APP_TILE.corner;
  if (outside < APP_FRAME.gap) return 0;
  if (outside < APP_FRAME.gap + APP_FRAME.line) return flat(3);
  const glow = 1 - (outside - APP_FRAME.gap - APP_FRAME.line) / APP_FRAME.glow;
  return glow > 0 ? 0.3 * glow : 0;
}

/** Sparse faint stars, the same on every render. */
function dust(x: number, y: number): number {
  const n = Math.sin(Math.floor(x / CELL) * 127.1 + Math.floor(y / CELL) * 311.7) * 43758.5453;
  const r = n - Math.floor(n);
  if (r > 0.012) return 0;
  return r < 0.003 ? flat(3) : r < 0.007 ? flat(2) : flat(1);
}

/** The scene in points: x 0–660 left to right, y 0–400 top to bottom. */
const scene = (x: number, y: number): { tone: number; accent: number } => {
  const muonX = PATH.cx + PATH.a * Math.cos(MUON.at);
  const muonY = PATH.cy - PATH.b * Math.sin(MUON.at);
  const dot = particle(x, y, muonX, muonY, MUON.radius);
  if (dot >= 1) return { tone: 0, accent: 1 };

  const depth = y - surfaceY(x);
  if (depth >= 0) return { tone: planetTone(depth), accent: 0 };

  const frame = appFrame(x, y);
  if (frame > 0) return { tone: frame, accent: 0 };

  const path = pathSample(x, y);
  if (path) return { tone: path.tone, accent: Math.max(path.accent, dot) };
  // A thin atmosphere above the horizon.
  const air = 0.12 * smoothstep(-16, 0, depth);
  return { tone: Math.max(air, twinkle(x, y), dust(x, y)), accent: dot };
};

const field: Field = (u, v) => scene(((u + 1) / 2) * DMG_LAYOUT.window.width, ((v + 1) / 2) * DMG_LAYOUT.window.height);

/** Renders the background at `scale` pixels per point (1, or 2 for Retina). */
export function renderDmgBackground(scale: number): Image {
  const { width, height } = DMG_LAYOUT.window;
  const columns = width / CELL;
  const rows = height / CELL;
  const cells = ditherField(field, { width: columns, height: rows, levels: LEVELS });
  const image = createImage(width * scale, height * scale);
  const cellPixels = CELL * scale;
  for (let y = 0; y < image.height; y++) {
    const sky = mix(SKY_TOP, SKY_BOTTOM, y / image.height);
    for (let x = 0; x < image.width; x++) {
      const index = cells[Math.floor(y / cellPixels) * columns + Math.floor(x / cellPixels)];
      const [r, g, b] = index > 0 ? COLORS[index - 1] : sky;
      image.rgba.set([Math.round(r), Math.round(g), Math.round(b), 255], (y * image.width + x) * 4);
    }
  }
  return image;
}

function mix(a: Rgb, b: Rgb, t: number): Rgb {
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
}
