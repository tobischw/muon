// Color math for Mermaid, which mixes colors itself with khroma and can't read the app's oklch
// tokens: everything it is given must be hex. Pure.

const OKLCH = /^oklch\(\s*([\d.]+%?)\s+([\d.]+%?)\s+([\d.]+|none)(?:deg)?\s*(?:\/\s*([\d.]+%?))?\s*\)$/i;

function amount(value: string, percentOf: number): number {
  return value.endsWith("%") ? (parseFloat(value) / 100) * percentOf : parseFloat(value);
}

function gamma(linear: number): number {
  const v = linear <= 0.0031308 ? 12.92 * linear : 1.055 * linear ** (1 / 2.4) - 0.055;
  return Math.round(Math.min(1, Math.max(0, v)) * 255);
}

/** An sRGB channel triple, 0–255. */
type Rgb = [number, number, number];

function oklchToRgb(l: number, c: number, hueDeg: number): Rgb {
  const h = (hueDeg * Math.PI) / 180;
  const a = c * Math.cos(h);
  const b = c * Math.sin(h);
  const lms = [
    (l + 0.3963377774 * a + 0.2158037573 * b) ** 3,
    (l - 0.1055613458 * a - 0.0638541728 * b) ** 3,
    (l - 0.0894841775 * a - 1.291485548 * b) ** 3,
  ] as const;
  return [
    gamma(4.0767416621 * lms[0] - 3.3077115913 * lms[1] + 0.2309699292 * lms[2]),
    gamma(-1.2684380046 * lms[0] + 2.6097574011 * lms[1] - 0.3413193965 * lms[2]),
    gamma(-0.0041960863 * lms[0] - 0.7034186147 * lms[1] + 1.707614701 * lms[2]),
  ];
}

function hex([r, g, b]: Rgb): string {
  return `#${[r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
}

function parseHex(color: string): Rgb | null {
  const m = color.match(/^#([\da-f]{6})$/i)?.[1];
  return m ? ([0, 2, 4].map((i) => parseInt(m.slice(i, i + 2), 16)) as Rgb) : null;
}

/** `top` laid over `under` at `alpha` (0–1), both `#rrggbb`. */
export function mix(top: string, under: string, alpha: number): string {
  const a = parseHex(top) ?? [0, 0, 0];
  const b = parseHex(under) ?? [255, 255, 255];
  return hex(a.map((v, i) => Math.round(v * alpha + b[i] * (1 - alpha))) as Rgb);
}

/**
 * An `oklch(…)` token as opaque `#rrggbb`. A translucent color is laid over `under` (itself hex),
 * as it would look on the page. Anything else (hex, named colors) passes through.
 */
export function toHex(color: string, under = "#ffffff"): string {
  const m = color.trim().match(OKLCH);
  if (!m) return color.trim();
  const [, l, c, h, alpha] = m;
  const rgb = hex(oklchToRgb(amount(l, 1), amount(c, 0.4), h === "none" ? 0 : parseFloat(h)));
  return alpha === undefined ? rgb : mix(rgb, under, amount(alpha, 1));
}
