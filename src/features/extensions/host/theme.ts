// The live design tokens frames get, so extension UI matches Muon's look in either theme and
// under extension color themes. The SDK sets them on the frame's <html> and toggles `dark`.
import type { ThemeState } from "@/lib/extension-host-api";

/** Every custom property declared in `:root` (src/styles/tokens.css), without the `--`. */
export const THEME_TOKENS = [
  "radius",
  "ui-font",
  "background",
  "foreground",
  "card",
  "card-foreground",
  "popover",
  "popover-foreground",
  "primary",
  "primary-foreground",
  "secondary",
  "secondary-foreground",
  "muted",
  "muted-foreground",
  "accent",
  "accent-foreground",
  "destructive",
  "border",
  "input",
  "ring",
  "status-working",
  "status-waiting",
  "status-done",
  "status-failed",
  "status-idle",
  "agent-0",
  "agent-1",
  "agent-2",
  "agent-3",
  "agent-4",
  "agent-5",
  "agent-6",
  "agent-7",
  "motion-fast",
  "motion-base",
  "motion-pop",
  "motion-rise",
  "motion-ease",
  "motion-arrive",
  "motion-arrive-ease",
  "motion-send",
  "motion-send-ease",
] as const;

/** The tokens' current values on the app's root element. */
export function readTheme(root: HTMLElement = document.documentElement): ThemeState {
  const style = getComputedStyle(root);
  const tokens: Record<string, string> = {};
  for (const name of THEME_TOKENS) {
    const value = style.getPropertyValue(`--${name}`).trim();
    if (value) tokens[name] = value;
  }
  return { dark: root.classList.contains("dark"), tokens };
}

/**
 * Calls `onChange` with the new theme whenever the root's class or inline style changes (light and
 * dark switch with the class; extension color themes set inline tokens). Returns a stop function.
 */
export function followTheme(onChange: (theme: ThemeState) => void): () => void {
  const root = document.documentElement;
  let last = JSON.stringify(readTheme(root));
  const observer = new MutationObserver(() => {
    const theme = readTheme(root);
    const json = JSON.stringify(theme);
    if (json === last) return;
    last = json;
    onChange(theme);
  });
  observer.observe(root, { attributes: true, attributeFilter: ["class", "style"] });
  return () => observer.disconnect();
}
