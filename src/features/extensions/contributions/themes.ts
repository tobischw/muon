// Contributed color themes, applied the same way whichever extension ships them (Muon's own
// defaults come from the bundled `muon.themes`). Values are validated again here, so nothing that
// reaches the document can inject CSS. Pure.
import type { Palette } from "@/features/inspector/monaco/themes";
import type { ColorToken, ThemeContribution, ThemeVariant } from "@/lib/protocol";

/** The `appearance.colorTheme` setting and its default: Muon's own theme, from `muon.themes`. */
export const COLOR_THEME_SETTING = "appearance.colorTheme";
export const DEFAULT_COLOR_THEME = "muon.themes/muon";

const COLOR_TOKEN = /^(background|foreground|card|card-foreground|popover|popover-foreground|primary|primary-foreground|secondary|secondary-foreground|muted|muted-foreground|accent|accent-foreground|destructive|border|input|ring|status-(working|waiting|done|failed|idle)|agent-[0-7])$/;
/** hex, rgb(), hsl() or oklch() with plain numbers only: no `;`, `}`, `url(` or `var(`. */
const CSS_COLOR = /^(#[0-9a-fA-F]{3,8}|(rgb|rgba|hsl|hsla|oklch)\([0-9.%,\s/+-]+\))$/;
const HEX_COLOR = /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/;

export function isSafeColor(value: string): boolean {
  return CSS_COLOR.test(value);
}

/** What was decided to show: for which selection, from which contributions (null: not loaded yet). */
export interface ShownTheme<T> {
  /** Null when the setting names no theme (the editor's Auto). */
  selected: string | null;
  contributions: readonly T[] | null;
  theme: T | undefined;
}

/**
 * The theme to show for `selected`, given what was shown before. A theme that isn't contributed
 * yet (contributions still loading, or its install's refresh still on the way) keeps the look on
 * screen instead of flashing Muon's own, and applies as soon as it arrives. Still missing once the
 * contributions change again, its extension is off: undefined, Muon's look.
 */
export function themeToShow<T extends { id: string }>(contributions: readonly T[] | null, selected: string | null, shown: ShownTheme<T> | null): ShownTheme<T> {
  const theme = contributions?.find((t) => t.id === selected);
  if (theme || !shown || selected === null) return { selected, contributions, theme };
  if (contributions === null || shown.selected !== selected) return { selected, contributions, theme: shown.theme };
  if (shown.contributions !== contributions) return { selected, contributions, theme: undefined };
  return shown;
}

/** The variant for the current appearance; a theme without one leaves Muon's tokens in place. */
export function themeVariant(theme: ThemeContribution | undefined, dark: boolean): ThemeVariant | null {
  return (dark ? theme?.dark : theme?.light) ?? null;
}

/** CSS custom properties to set on the root, e.g. ["--background", "#fff"]. Invalid entries are dropped. */
export function tokenProperties(variant: ThemeVariant | null): [string, string][] {
  if (!variant) return [];
  return Object.entries(variant.colors).flatMap(([token, value]) =>
    COLOR_TOKEN.test(token) && typeof value === "string" && isSafeColor(value.trim()) ? [[`--${token as ColorToken}`, value.trim()]] : [],
  );
}

/** The variant's editor palette, hex values only: Monaco throws on any other token color. */
export function editorPalette(variant: ThemeVariant | null): Partial<Palette> | undefined {
  if (!variant) return undefined;
  return Object.fromEntries(Object.entries(variant.editor ?? {}).filter(([, value]) => HEX_COLOR.test(value)));
}
