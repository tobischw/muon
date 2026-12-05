// Brand scenes: pictures as functions of position and time, ready to dither.
// Imports carry `.ts` so tools/brand can run the pure brand modules under plain Node.
import { clamp01, NOTHING, type Field } from "./dither.ts";
import { angleBehind, ellipseDistance, rotate, roundRectDistance, segmentDistance, smoothstep, sphereShade } from "./shapes.ts";

/** A picture at `time` seconds. Time 0 is the resting frame, shown when motion is reduced. */
export type Scene = (time: number) => Field;

const TAU = Math.PI * 2;

/** A glowing accent dot with a soft dithered halo. */
function particle(x: number, y: number, cx: number, cy: number, r: number): number {
  const d = Math.hypot(x - cx, y - cy);
  if (d <= r) return 1;
  return 0.3 * smoothstep(r * 1.7, r, d);
}

/** Sparse ink around a sphere, like a faint atmosphere. */
function halo(x: number, y: number, cx: number, cy: number, r: number, reach: number): number {
  return 0.12 * smoothstep(r + reach, r, Math.hypot(x - cx, y - cy));
}

/** The muon: a lit orb with a tilted orbit, and a particle trailing accent around it. */
export const orbScene: Scene = (time) => {
  const tilt = -0.42;
  const a = 0.9;
  const b = 0.29;
  const r = 0.5;
  const ring = 0.042;
  const trailLength = 2.4;
  const at = 0.55 + time * (TAU / 9);
  const [px, py] = rotate(a * Math.cos(at), b * Math.sin(at), -tilt);
  const particleInFront = Math.sin(at) > 0;

  return (x, y) => {
    const shade = sphereShade(x, y, 0, 0, r);
    const [ox, oy] = rotate(x, y, tilt);
    const orbit = ellipseDistance(ox, oy, a, b);
    // The back half of the orbit (above the center line) passes behind the orb.
    const hidden = shade >= 0 && oy < 0;

    const dot = particleInFront || shade < 0 ? particle(x, y, px, py, 0.075) : 0;
    if (dot >= 1) return { tone: 0, accent: 1 };

    if (orbit.distance < ring && !hidden) {
      const behind = angleBehind(at, orbit.angle);
      const trail = behind < trailLength ? Math.pow(1 - behind / trailLength, 1.6) : 0;
      // Fainter toward the far end, so the orbit reads as receding.
      return { tone: 0.3 + 0.12 * Math.sin(orbit.angle), accent: Math.max(trail * 0.95, dot) };
    }
    if (shade >= 0) return { tone: shade, accent: dot };
    return { tone: halo(x, y, 0, 0, r, 0.16), accent: dot };
  };
};

/** Connect a provider: two nodes joined by a link, with a packet crossing it. */
export const connectScene: Scene = (time) => {
  const from = { x: -0.5, y: 0.14, r: 0.3 };
  const to = { x: 0.56, y: -0.2, r: 0.2 };
  const packet = (0.62 + time / 3.2) % 1;
  const trailLength = 0.32;

  return (x, y) => {
    const fromShade = sphereShade(x, y, from.x, from.y, from.r);
    if (fromShade >= 0) return { tone: fromShade, accent: 0 };
    const toShade = sphereShade(x, y, to.x, to.y, to.r);
    if (toShade >= 0) return { tone: toShade, accent: 0 };

    const link = segmentDistance(x, y, from.x, from.y, to.x, to.y);
    if (link.distance < 0.032) {
      const behind = packet - link.along;
      const trail = behind >= 0 && behind < trailLength ? 1 - behind / trailLength : 0;
      const dash = (link.along * 9 - time * 0.6) % 1 < 0.55 ? 0.5 : 0.22;
      return { tone: dash, accent: trail };
    }

    const signal = Math.abs(Math.hypot(x - to.x, y - to.y) - (to.r + 0.13));
    if (signal < 0.022) return { tone: 0.3, accent: 0 };
    return { tone: halo(x, y, from.x, from.y, from.r, 0.16) + halo(x, y, to.x, to.y, to.r, 0.12), accent: 0 };
  };
};

/** How agents work: a segmented gauge with its needle near the top of the range. */
export const gaugeScene: Scene = (time) => {
  const cx = 0;
  const cy = 0.26;
  const inner = 0.6;
  const outer = 0.84;
  const segments = 11;
  const value = 0.76 + 0.04 * Math.sin(time * 0.8);
  const needleAngle = Math.PI * (1 - value);
  const needleLength = 0.68;
  const nx = cx + Math.cos(needleAngle) * needleLength;
  const ny = cy - Math.sin(needleAngle) * needleLength;

  return (x, y) => {
    const hub = sphereShade(x, y, cx, cy, 0.12);
    if (hub >= 0) return { tone: hub, accent: 0 };

    const needle = segmentDistance(x, y, cx, cy, nx, ny);
    const width = 0.045 * (1 - needle.along * 0.6);
    if (needle.distance < width) return needle.along > 0.8 ? { tone: 0, accent: 1 } : { tone: 0.95, accent: 0 };

    const d = Math.hypot(x - cx, y - cy);
    const angle = Math.atan2(cy - y, x - cx);
    if (d < inner || d > outer || angle < 0) return NOTHING;
    const progress = 1 - angle / Math.PI;
    const inGap = (progress * segments) % 1 < 0.14;
    if (inGap) return NOTHING;
    // Lit from the inside edge outward, and brighter toward the filled end.
    const depth = 1 - (d - inner) / (outer - inner);
    const filled = progress <= value;
    return { tone: filled ? clamp01(0.2 + 0.7 * progress + 0.15 * depth) : 0.12, accent: 0 };
  };
};

/** Open a project: a folder with a particle rising out of it. */
export const folderScene: Scene = (time) => {
  const bob = 0.04 * Math.sin(time * 1.1);
  const dot = { x: 0.2, y: -0.6 + bob };
  const lidTop = -0.12;
  const lidBottom = 0.6;

  return (x, y) => {
    const p = particle(x, y, dot.x, dot.y, 0.075);
    if (p >= 1) return { tone: 0, accent: 1 };

    // The front panel leans back a little, so the folder reads as open.
    const shear = x + (y - lidBottom) * 0.14;
    const front = roundRectDistance(shear, y, 0, (lidTop + lidBottom) / 2, 0.74, (lidBottom - lidTop) / 2, 0.07);
    if (front < 0) {
      const lit = 1 - (y - lidTop) / (lidBottom - lidTop);
      return { tone: 0.3 + 0.62 * lit, accent: 0 };
    }

    const back = Math.min(
      roundRectDistance(x, y, 0, 0.1, 0.7, 0.44, 0.07),
      roundRectDistance(x, y, -0.43, -0.34, 0.27, 0.1, 0.06),
    );
    if (back < 0) return { tone: 0.28, accent: 0 };

    // A thin wake below the particle, back down into the folder.
    const wake = Math.abs(x - dot.x) < 0.018 && y > dot.y && y < lidTop ? 1 - (y - dot.y) / (lidTop - dot.y) : 0;
    return { tone: 0, accent: Math.max(p, wake * 0.85) };
  };
};
