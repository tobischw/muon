// Mermaid is large: loaded on the first diagram, then shared. Renders run one at a time,
// because Mermaid's config is global and a theme change re-initializes it.
import type { Mermaid } from "mermaid";
import { THEME_TOKENS, fontFamily, mermaidConfig, type ThemeTokens } from "./theme";

let loading: Promise<Mermaid> | null = null;
let queue: Promise<unknown> = Promise.resolve();
let appliedConfig = "";
let renders = 0;

function load(): Promise<Mermaid> {
  loading ??= import("mermaid").then((module) => module.default);
  return loading;
}

/** Mermaid sizes boxes by measuring text, so the font must be loaded first or labels get clipped. */
function fontsLoaded(): Promise<unknown> {
  const font = fontFamily(readTokens());
  return Promise.all(["400", "500", "600"].map((weight) => document.fonts.load(`${weight} 13px ${font}`)));
}

/** The app's tokens as they are now; read after the `dark` class has been applied. */
function readTokens(): ThemeTokens {
  const style = getComputedStyle(document.documentElement);
  return Object.fromEntries(THEME_TOKENS.map((token) => [token, style.getPropertyValue(`--${token}`)])) as ThemeTokens;
}

function applyTheme(mermaid: Mermaid, dark: boolean): void {
  const config = mermaidConfig(readTokens(), dark);
  const key = JSON.stringify(config);
  if (key === appliedConfig) return;
  appliedConfig = key;
  mermaid.initialize(config);
}

async function renderNow(code: string, dark: boolean): Promise<string> {
  const [mermaid] = await Promise.all([load(), fontsLoaded()]);
  applyTheme(mermaid, dark);
  // Ids end up in CSS selectors inside the SVG, so they must be unique and selector-safe.
  const { svg } = await mermaid.render(`mermaid-${++renders}`, code);
  return svg;
}

/** Mermaid source as an SVG string, themed for the app. Rejects with Mermaid's parse message. */
export function renderMermaid(code: string, dark: boolean): Promise<string> {
  const result = queue.then(() => renderNow(code, dark));
  queue = result.catch(() => undefined);
  return result;
}

/** Mermaid's error as one readable message. */
export function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}
