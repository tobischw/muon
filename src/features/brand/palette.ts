// Muon's brand colors. The app itself stays black and white; only brand art (the app icon,
// the start screen mark and the onboarding illustrations) uses these.

/** Colors for dithered art on one background: an ink ramp from faintest to strongest, and a sparing accent. */
export interface BrandRamp {
  ink: readonly string[];
  accent: string;
}

/** On dark backgrounds the ramp climbs toward lilac; on light ones it deepens toward ink violet. */
export const BRAND_RAMPS = {
  dark: {
    ink: ["#2A1B4D", "#4B2E9A", "#7550E6", "#A88BFF", "#DCD0FF"],
    accent: "#7CFFB2",
  },
  light: {
    ink: ["#E6DEFF", "#BCA5FF", "#8B63F2", "#5B2FCF", "#2C1373"],
    accent: "#12B76A",
  },
} as const satisfies Record<"dark" | "light", BrandRamp>;

/** The app icon's tile: a near-black violet, lighter at the top. */
export const ICON_TILE = { top: "#1A1230", bottom: "#06050B" } as const;

export type Rgb = readonly [number, number, number];

/** `#rrggbb` as 0–255 channels. */
export function hexToRgb(hex: string): Rgb {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}
