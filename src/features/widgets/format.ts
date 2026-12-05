// Small judgments the widget nodes make about what an agent sent. Pure.

export type ChangeDirection = "up" | "down" | "flat";

/** Which way a stat's change points, by its leading sign or arrow ("+3%", "−2", "↓ 4"). */
export function changeDirection(change: string): ChangeDirection {
  const lead = change.trim()[0];
  if (lead === "+" || lead === "↑" || lead === "▲") return "up";
  if (lead === "-" || lead === "−" || lead === "↓" || lead === "▼") return "down";
  return "flat";
}

/** A progress value (0 to 1) as a whole percentage, clamped. */
export function progressPercent(value: number): number {
  return Number.isFinite(value) ? Math.round(Math.min(1, Math.max(0, value)) * 100) : 0;
}

export function isWebUrl(src: string): boolean {
  return /^https?:\/\//i.test(src);
}

/** A preview target as a URL to load, or null for a worktree path or artifact. `localhost:3000` gets http. */
export function previewUrl(target: string): string | null {
  if (isWebUrl(target)) return target;
  if (/^(localhost|127\.0\.0\.1|0\.0\.0\.0)(:\d+)?(\/|$)/i.test(target)) return `http://${target}`;
  return null;
}

/**
 * Whether a previewed page may load in the app: only local dev servers. The window's CSP and
 * navigation guard keep frames off other hosts, so a frame can't carry data out by navigating.
 */
export function framesInApp(url: string): boolean {
  try {
    const { protocol, hostname } = new URL(url);
    if (protocol === "https:") return hostname === "localhost";
    return protocol === "http:" && ["localhost", "127.0.0.1", "0.0.0.0"].includes(hostname);
  } catch {
    return false;
  }
}

const DEFAULT_PREVIEW_HEIGHT = 320;
const MIN_PREVIEW_HEIGHT = 120;
const MAX_PREVIEW_HEIGHT = 800;

export function previewHeight(height: number | null): number {
  if (height === null || !Number.isFinite(height)) return DEFAULT_PREVIEW_HEIGHT;
  return Math.min(MAX_PREVIEW_HEIGHT, Math.max(MIN_PREVIEW_HEIGHT, Math.round(height)));
}

/**
 * The sandbox for a previewed URL. Pages keep their own origin so they work, except one that shares
 * the app's origin: it would reach into the app, so it runs opaque.
 */
export function iframeSandbox(url: string, appOrigin: string): string {
  const base = "allow-scripts allow-forms allow-popups";
  return originOf(url) === appOrigin ? base : `${base} allow-same-origin`;
}

function originOf(url: string): string | null {
  try {
    return new URL(url).origin;
  } catch {
    return null;
  }
}

/** A slider's reading with its unit: "40%", "3 GB". */
export function formatReading(value: number, unit: string | null): string {
  if (!unit) return String(value);
  return /^[%°'"]/.test(unit) ? `${value}${unit}` : `${value} ${unit}`;
}
