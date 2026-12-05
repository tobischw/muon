// Small geometry helpers for brand scenes. Coordinates follow `Field`: y grows downward.

/** Where the light comes from: up and to the left, toward the viewer. */
const LIGHT = normalize(-0.55, -0.65, 0.55);

export function smoothstep(edge0: number, edge1: number, x: number): number {
  const t = Math.min(1, Math.max(0, (x - edge0) / (edge1 - edge0)));
  return t * t * (3 - 2 * t);
}

/** A glowing accent dot with a soft dithered halo: 1 inside radius `r`, fading just outside it. */
export function particle(x: number, y: number, cx: number, cy: number, r: number): number {
  const d = Math.hypot(x - cx, y - cy);
  if (d <= r) return 1;
  return 0.3 * smoothstep(r * 1.7, r, d);
}

/** Sparse ink around a sphere, like a faint atmosphere. */
export function halo(x: number, y: number, cx: number, cy: number, r: number, reach: number): number {
  return 0.12 * smoothstep(r + reach, r, Math.hypot(x - cx, y - cy));
}

/** `x` rotated by `angle` radians about the origin. */
export function rotate(x: number, y: number, angle: number): [number, number] {
  const c = Math.cos(angle);
  const s = Math.sin(angle);
  return [x * c - y * s, x * s + y * c];
}

/** Brightness 0–1 of a lit sphere at (x, y), or -1 outside it. */
export function sphereShade(x: number, y: number, cx: number, cy: number, r: number): number {
  const nx = (x - cx) / r;
  const ny = (y - cy) / r;
  const d2 = nx * nx + ny * ny;
  if (d2 > 1) return -1;
  const nz = Math.sqrt(1 - d2);
  const lambert = Math.max(0, nx * LIGHT[0] + ny * LIGHT[1] + nz * LIGHT[2]);
  // A faint rim on the shadow side keeps the silhouette round.
  const rim = Math.pow(1 - nz, 3) * Math.max(0, nx * 0.6 + ny * 0.6) * 0.5;
  return Math.min(1, 0.06 + 0.94 * Math.pow(lambert, 1.15) + rim);
}

/** Distance from (x, y) to the ellipse with semi-axes a and b, and the parametric angle of the nearest point. */
export function ellipseDistance(x: number, y: number, a: number, b: number): { distance: number; angle: number } {
  const f = (x * x) / (a * a) + (y * y) / (b * b) - 1;
  const gx = (2 * x) / (a * a);
  const gy = (2 * y) / (b * b);
  const gradient = Math.hypot(gx, gy) || 1;
  return { distance: Math.abs(f) / gradient, angle: Math.atan2(y / b, x / a) };
}

/** Signed distance to a rounded rectangle centered at (cx, cy); negative inside. */
export function roundRectDistance(x: number, y: number, cx: number, cy: number, hw: number, hh: number, r: number): number {
  const qx = Math.abs(x - cx) - hw + r;
  const qy = Math.abs(y - cy) - hh + r;
  return Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - r;
}

/** Distance from (x, y) to segment a–b, and how far along it (0–1) the nearest point is. */
export function segmentDistance(x: number, y: number, ax: number, ay: number, bx: number, by: number): { distance: number; along: number } {
  const dx = bx - ax;
  const dy = by - ay;
  const along = Math.min(1, Math.max(0, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)));
  return { distance: Math.hypot(x - ax - along * dx, y - ay - along * dy), along };
}

/** `a - b` wrapped into [0, 2π). */
export function angleBehind(a: number, b: number): number {
  const full = Math.PI * 2;
  return (((a - b) % full) + full) % full;
}

function normalize(x: number, y: number, z: number): [number, number, number] {
  const length = Math.hypot(x, y, z);
  return [x / length, y / length, z / length];
}
