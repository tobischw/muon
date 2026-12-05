// Brand scenes for the landing page's feature sections, in the family of the app's own scenes.
// Imports carry `.ts` so a plain Node script can render these too.
import { NOTHING } from "../../src/features/brand/dither.ts";
import type { Scene } from "../../src/features/brand/scenes.ts";
import { angleBehind, ellipseDistance, rotate, roundRectDistance, segmentDistance, smoothstep, sphereShade } from "../../src/features/brand/shapes.ts";

const TAU = Math.PI * 2;

type Point = readonly [number, number];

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

/** A path through `points`, with each point's distance along it, so packets can travel it at even speed. */
interface Path {
  points: readonly Point[];
  lengths: readonly number[];
  length: number;
}

function path(points: readonly Point[]): Path {
  const lengths = [0];
  for (let i = 1; i < points.length; i++) {
    const [ax, ay] = points[i - 1];
    const [bx, by] = points[i];
    lengths.push(lengths[i - 1] + Math.hypot(bx - ax, by - ay));
  }
  return { points, lengths, length: lengths[lengths.length - 1] };
}

/** Distance from (x, y) to the path, and how far along it the nearest point is. */
function pathDistance({ points, lengths }: Path, x: number, y: number): { distance: number; along: number } {
  let best = { distance: Infinity, along: 0 };
  for (let i = 1; i < points.length; i++) {
    const [ax, ay] = points[i - 1];
    const [bx, by] = points[i];
    const segment = segmentDistance(x, y, ax, ay, bx, by);
    if (segment.distance < best.distance) {
      best = { distance: segment.distance, along: lengths[i - 1] + segment.along * (lengths[i] - lengths[i - 1]) };
    }
  }
  return best;
}

/** The point `along` the path. */
function pathPoint({ points, lengths }: Path, along: number): Point {
  for (let i = 1; i < points.length; i++) {
    if (along <= lengths[i] || i === points.length - 1) {
      const t = (along - lengths[i - 1]) / (lengths[i] - lengths[i - 1] || 1);
      const [ax, ay] = points[i - 1];
      const [bx, by] = points[i];
      return [ax + (bx - ax) * t, ay + (by - ay) * t];
    }
  }
  return points[0];
}

/** A git-graph style bend: eases sideways from `from` to `to` while moving steadily up or down. */
function bend(from: Point, to: Point, steps = 14): Point[] {
  return Array.from({ length: steps + 1 }, (_, i) => {
    const t = i / steps;
    return [from[0] + (to[0] - from[0]) * smoothstep(0, 1, t), from[1] + (to[1] - from[1]) * t] as Point;
  });
}

/** How much accent a trail leaves `behind` its head, fading over `length`. */
function trail(behind: number, length: number): number {
  return behind >= 0 && behind < length ? Math.pow(1 - behind / length, 1.4) : 0;
}

/** Threads: a root that branches into child threads, with a packet visiting each in turn. */
export const threadsScene: Scene = (time) => {
  const root = { x: 0, y: -0.46, r: 0.25 };
  const children = [
    { x: -0.62, y: 0.46, r: 0.15 },
    { x: 0, y: 0.58, r: 0.15 },
    { x: 0.62, y: 0.46, r: 0.15 },
  ];
  const perBranch = 1.8;
  const step = 0.45 + time / perBranch;
  const active = Math.floor(step) % children.length;
  const progress = step % 1;
  const child = children[active];
  const span = Math.hypot(child.x - root.x, child.y - root.y);
  const start = root.r / span;
  const end = 1 - child.r / span;
  const head = start + (end - start) * smoothstep(0, 0.75, progress);
  const hx = root.x + (child.x - root.x) * head;
  const hy = root.y + (child.y - root.y) * head;
  // Once the packet lands, the child answers with a ring that widens and fades.
  const landed = smoothstep(0.7, 0.8, progress) * (1 - smoothstep(0.8, 1, progress));
  const ringRadius = child.r + 0.06 + 0.1 * smoothstep(0.7, 1, progress);

  return (x, y) => {
    const rootShade = sphereShade(x, y, root.x, root.y, root.r);
    if (rootShade >= 0) return { tone: rootShade, accent: 0 };
    for (const c of children) {
      const shade = sphereShade(x, y, c.x, c.y, c.r);
      if (shade >= 0) return { tone: shade, accent: 0 };
    }

    const dot = progress < 0.75 ? particle(x, y, hx, hy, 0.06) : 0;
    if (dot >= 1) return { tone: 0, accent: 1 };

    for (let i = 0; i < children.length; i++) {
      const c = children[i];
      const link = segmentDistance(x, y, root.x, root.y, c.x, c.y);
      if (link.distance < 0.028) {
        if (i !== active) return { tone: 0.3, accent: dot };
        const behind = ((head - link.along) * span) / 0.4;
        return { tone: 0.46, accent: Math.max(dot, progress < 0.85 ? trail(behind, 1) : 0) };
      }
    }

    if (landed > 0 && Math.abs(Math.hypot(x - child.x, y - child.y) - ringRadius) < 0.02) {
      return { tone: 0.4 * landed, accent: 0 };
    }
    const glow = halo(x, y, root.x, root.y, root.r, 0.16) + children.reduce((sum, c) => sum + halo(x, y, c.x, c.y, c.r, 0.1), 0);
    return { tone: glow, accent: dot };
  };
};

/** Subagents: three orbs, each with its own orbit and its own pace, all running at once. */
export const parallelScene: Scene = (time) => {
  const orbs = [
    { x: 0, y: -0.44, period: 3.1, offset: 0.1 },
    { x: -0.5, y: 0.42, period: 4.4, offset: 0.62 },
    { x: 0.5, y: 0.42, period: 2.4, offset: 0.35 },
  ];
  const r = 0.16;
  const orbit = 0.31;
  const ring = 0.03;
  const trailLength = 2.2;
  const heads = orbs.map((o) => {
    const angle = (o.offset + time / o.period) * TAU;
    return { angle, x: o.x + Math.sin(angle) * orbit, y: o.y - Math.cos(angle) * orbit };
  });

  return (x, y) => {
    let glow = 0;
    for (let i = 0; i < orbs.length; i++) {
      const o = orbs[i];
      const h = heads[i];
      const dot = particle(x, y, h.x, h.y, 0.055);
      if (dot >= 1) return { tone: 0, accent: 1 };

      const shade = sphereShade(x, y, o.x, o.y, r);
      if (shade >= 0) return { tone: shade, accent: 0 };

      const d = Math.hypot(x - o.x, y - o.y);
      if (Math.abs(d - orbit) < ring) {
        // Clockwise from the top, so the trail follows the head the way it moves.
        const angle = Math.atan2(x - o.x, o.y - y);
        return { tone: 0.3, accent: Math.max(dot, 0.95 * trail(angleBehind(h.angle, angle), trailLength)) };
      }
      if (dot > 0) return { tone: 0, accent: dot };
      glow += halo(x, y, o.x, o.y, r, 0.1);
    }
    return { tone: glow, accent: 0 };
  };
};

/** Worktrees: a main line with two branches curving off it, and a new commit landing on one. */
export const worktreeScene: Scene = (time) => {
  const mainX = -0.55;
  const mainCommits: Point[] = [
    [mainX, 0.62],
    [mainX, 0.02],
    [mainX, -0.58],
  ];
  const near = path([...bend([mainX, 0.02], [0, -0.34]), [0, -0.8]]);
  const far = path([...bend([mainX, 0.62], [0.55, 0.2]), [0.55, -0.5]]);
  const branchCommits: Point[] = [
    [0, -0.42],
    [0, -0.8],
    [0.55, 0.08],
  ];
  const commitR = 0.1;
  const newest = pathPoint(far, far.length);

  // The packet runs from the fork to the branch tip, then rests there as the newest commit.
  const cycle = 4.6;
  const phase = (0.82 + time / cycle) % 1;
  const travelling = phase < 0.6;
  const headAlong = smoothstep(0, 0.6, phase) * far.length;
  const [hx, hy] = pathPoint(far, headAlong);
  // On landing, a ring widens out from the new commit and fades.
  const ripple = travelling ? 0 : 1 - smoothstep(0.6, 0.95, phase);
  const rippleRadius = commitR + 0.04 + 0.14 * smoothstep(0.6, 0.95, phase);

  return (x, y) => {
    if (travelling) {
      const dot = particle(x, y, hx, hy, 0.07);
      if (dot >= 1) return { tone: 0, accent: 1 };
    } else if (Math.hypot(x - newest[0], y - newest[1]) <= commitR) {
      return { tone: 0, accent: 1 };
    }

    for (const [cx, cy] of [...mainCommits, ...branchCommits]) {
      const shade = sphereShade(x, y, cx, cy, commitR);
      if (shade >= 0) return { tone: shade, accent: 0 };
    }

    // An empty slot marks where the commit is about to land.
    const fromNewest = Math.hypot(x - newest[0], y - newest[1]);
    if (travelling && Math.abs(fromNewest - commitR) < 0.022) return { tone: 0.32, accent: 0 };
    if (ripple > 0 && Math.abs(fromNewest - rippleRadius) < 0.02) return { tone: 0.45 * ripple, accent: 0 };

    const farLink = pathDistance(far, x, y);
    if (farLink.distance < 0.026 && farLink.along <= far.length) {
      const behind = headAlong - farLink.along;
      return { tone: 0.42, accent: travelling ? trail(behind, 0.5) : 0 };
    }
    if (pathDistance(near, x, y).distance < 0.026) return { tone: 0.32, accent: 0 };

    // The main line fades out at both ends, as history running on past the frame.
    if (Math.abs(x - mainX) < 0.032 && Math.abs(y) < 0.96) return { tone: 0.5 * smoothstep(0.96, 0.7, Math.abs(y)) + 0.04, accent: 0 };

    return { tone: 0, accent: travelling ? particle(x, y, hx, hy, 0.07) : 0 };
  };
};

/** Checkpoints: a stack of saved layers, with a fork leaving one of them and a packet riding it out. */
export const checkpointScene: Scene = (time) => {
  const cx = -0.24;
  const layers = [-0.44, -0.18, 0.08, 0.34];
  const forked = 2;
  const halfWidth = 0.58;
  const halfDepth = 0.3;
  const thickness = 0.07;
  const corner: Point = [cx + halfWidth, layers[forked]];
  const node = { x: 0.7, y: -0.56, r: 0.13 };
  const fork = path([corner, [0.6, corner[1]], ...bend([0.6, corner[1]], [node.x, corner[1] - 0.32]).slice(1), [node.x, node.y]]);
  const cycle = 3.8;
  const phase = (0.5 + time / cycle) % 1;
  const headAlong = smoothstep(0, 0.85, phase) * fork.length;
  const [hx, hy] = pathPoint(fork, headAlong);
  const travelling = phase < 0.85;

  /** Where (x, y) falls on a layer's top face, in its own plane coordinates (each -0.5…0.5). */
  const plane = (x: number, y: number, top: number): Point => {
    const dx = (x - cx) / (2 * halfWidth);
    const dy = (y - top) / (2 * halfDepth);
    return [dx + dy, dy - dx];
  };
  const inside = ([p, q]: Point) => roundRectDistance(p, q, 0, 0, 0.5, 0.5, 0.09) < 0;

  return (x, y) => {
    const dot = travelling ? particle(x, y, hx, hy, 0.065) : 0;
    if (dot >= 1) return { tone: 0, accent: 1 };

    const nodeShade = sphereShade(x, y, node.x, node.y, node.r);
    if (nodeShade >= 0) return { tone: nodeShade, accent: 0 };

    // Top layer first: each layer hides the back of the ones below it.
    for (let i = 0; i < layers.length; i++) {
      const face = plane(x, y, layers[i]);
      const depth = 1 - i * 0.14;
      if (inside(face)) {
        const [p, q] = face;
        // Lit from the back left corner, like the spheres.
        const lit = 0.5 - (p + q) / 2 + 0.25 * (q - p);
        return { tone: (0.36 + 0.42 * lit) * depth + (i === forked ? 0.06 : 0), accent: 0 };
      }
      if (inside(plane(x, y - thickness, layers[i]))) {
        const leftSide = x < cx;
        return { tone: (leftSide ? 0.26 : 0.16) * depth, accent: 0 };
      }
    }

    const link = pathDistance(fork, x, y);
    if (link.distance < 0.026) {
      return { tone: 0.38, accent: Math.max(dot, travelling ? trail(headAlong - link.along, 0.55) : 0) };
    }
    return { tone: halo(x, y, node.x, node.y, node.r, 0.12), accent: dot };
  };
};

/** The horizon: a planet's lit edge rising from the bottom, with a particle on a wide tilted orbit. */
export const horizonScene: Scene = (time) => {
  // Drawn at 4:1, so x is stretched to keep circles round.
  const aspect = 4;
  const planet = { x: 0, y: 8.25, r: 8 };
  const orbitCenter = { x: 0, y: 0.42 };
  const tilt = 0.05;
  const a = 3.55;
  const b = 0.4;
  const ring = 0.04;
  const trailLength = 1.2;
  const at = 2.0 + time * (TAU / 18);
  const [ox, oy] = rotate(a * Math.cos(at), b * Math.sin(at), -tilt);
  const px = orbitCenter.x + ox;
  const py = orbitCenter.y + oy;
  const particleInFront = Math.sin(at) > 0;

  return (u, y) => {
    const x = u * aspect;
    const shade = sphereShade(x, y, planet.x, planet.y, planet.r);
    const [ex, ey] = rotate(x - orbitCenter.x, y - orbitCenter.y, tilt);
    const orbit = ellipseDistance(ex, ey, a, b);
    // The far half of the orbit passes behind the planet.
    const hidden = shade >= 0 && ey < 0;

    const dot = particleInFront || shade < 0 ? particle(x, y, px, py, 0.08) : 0;
    if (dot >= 1) return { tone: 0, accent: 1 };

    if (orbit.distance < ring && !hidden) {
      const behind = angleBehind(at, orbit.angle);
      return { tone: 0.26 + 0.1 * Math.sin(orbit.angle), accent: Math.max(0.95 * trail(behind, trailLength), dot) };
    }
    if (shade >= 0) {
      // Only the rim catches the light, so the body stays dark under the text above it.
      const depth = planet.r - Math.hypot(x - planet.x, y - planet.y);
      return { tone: 0.06 + 0.14 * shade + 0.8 * shade * smoothstep(0.2, 0, depth), accent: dot };
    }
    if (dot > 0) return { tone: 0, accent: dot };
    const glow = halo(x, y, planet.x, planet.y, planet.r, 0.3);
    return glow > 0 ? { tone: glow, accent: 0 } : NOTHING;
  };
};
