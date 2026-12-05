// Contributed editor themes as Monaco theme data, and which one the `editor.theme` setting names.
// Muon's own editor look is two of them (Muon Light and Muon Dark in the bundled muon.themes),
// so every editor theme goes through the same path. Pure.
import type { editor } from "monaco-editor";
import { withPalette, type Palette } from "@/features/inspector/monaco/themes";
import type { EditorThemeContribution, JsonValue } from "@/lib/protocol";
import { convertVsCodeTheme, longHex } from "./vscode-theme";

/** The `editor.theme` setting and its default, which follows the color theme. */
export const EDITOR_THEME_SETTING = "editor.theme";
export const AUTO_EDITOR_THEME = "auto";

/** Auto's editor themes, laid under the color theme's palette. */
export const MUON_EDITOR_THEMES = { light: "muon.themes/muon-light", dark: "muon.themes/muon-dark" } as const;

export type MonacoTheme = editor.IStandaloneThemeData;

/** A theme ready for `monaco.editor.defineTheme`, under a name Monaco accepts. */
export interface ResolvedEditorTheme {
  name: string;
  data: MonacoTheme;
}

type JsonObject = { [key: string]: JsonValue };

const BASES = new Set<string>(["vs", "vs-dark", "hc-black", "hc-light"]);

function isObject(value: JsonValue | undefined): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** A Monaco-format file as theme data. The engine validated it; this only drops what Monaco would choke on. */
function monacoTheme(theme: JsonValue, dark: boolean): MonacoTheme {
  const source = isObject(theme) ? theme : {};
  const base = typeof source.base === "string" && BASES.has(source.base) ? (source.base as editor.BuiltinTheme) : dark ? "vs-dark" : "vs";
  const rules: editor.ITokenThemeRule[] = [];
  for (const rule of Array.isArray(source.rules) ? source.rules : []) {
    if (!isObject(rule) || typeof rule.token !== "string") continue;
    const out: editor.ITokenThemeRule = { token: rule.token };
    const foreground = longHex(rule.foreground);
    const background = longHex(rule.background);
    if (foreground) out.foreground = foreground;
    if (background) out.background = background;
    if (typeof rule.fontStyle === "string") out.fontStyle = rule.fontStyle;
    rules.push(out);
  }
  const colors: editor.IColors = {};
  for (const [id, value] of Object.entries(isObject(source.colors) ? source.colors : {})) {
    // Six or eight digits: Monaco turns editor.foreground into a token color, which throws on #rgb.
    const color = longHex(value);
    if (color) colors[id] = color;
  }
  return { base, inherit: source.inherit !== false, rules, colors };
}

const converted = new WeakMap<EditorThemeContribution, MonacoTheme>();

/** A contribution as Monaco theme data, converted once per contribution. */
export function toMonacoTheme(theme: EditorThemeContribution): MonacoTheme {
  let data = converted.get(theme);
  if (!data) {
    data = theme.format === "vscode" ? convertVsCodeTheme(theme.theme, theme.appearance) : monacoTheme(theme.theme, theme.appearance === "dark");
    converted.set(theme, data);
  }
  return data;
}

/** Monaco theme names may use [a-z0-9-] only. */
function themeName(...parts: string[]): string {
  return ["muon", ...parts].join("-").toLowerCase().replace(/[^a-z0-9-]/g, "-");
}

export interface EditorThemeInputs {
  /** The `editor.theme` value: "auto" or "<extensionId>/<themeId>". */
  choice: string;
  editorThemes: readonly EditorThemeContribution[];
  dark: boolean;
  /** The color theme in use and its palette for this appearance, which Auto lays over Muon's editor theme. */
  colorThemeId: string | null;
  palette: Partial<Palette> | undefined;
}

/**
 * The editor theme to show. A chosen theme is used as is, in light and dark mode alike; Auto, or a
 * choice whose extension is off, is Muon's editor theme for the appearance under the color theme's
 * palette (Monaco's plain one if muon.themes is off too).
 */
export function resolveEditorTheme({ choice, editorThemes, dark, colorThemeId, palette }: EditorThemeInputs): ResolvedEditorTheme {
  const chosen = choice === AUTO_EDITOR_THEME ? undefined : editorThemes.find((t) => t.id === choice);
  if (chosen) return { name: themeName(chosen.id), data: toMonacoTheme(chosen) };

  const muon = editorThemes.find((t) => t.id === MUON_EDITOR_THEMES[dark ? "dark" : "light"]);
  const base: MonacoTheme = muon ? toMonacoTheme(muon) : { base: dark ? "vs-dark" : "vs", inherit: true, rules: [], colors: {} };
  const hasPalette = palette !== undefined && Object.keys(palette).length > 0;
  return {
    name: themeName("auto", dark ? "dark" : "light", hasPalette && colorThemeId ? colorThemeId : "plain"),
    data: hasPalette ? withPalette(base, palette) : base,
  };
}

/** A theme at a glance: its background, text color and the colors of a few common tokens. */
export interface EditorSwatch {
  background: string;
  foreground: string;
  accents: string[];
}

const SWATCH_TOKENS = ["keyword", "string", "number", "type", "comment"];

/** The swatch of an editor theme; colors it doesn't set fall back to plain light or dark ones. */
export function editorSwatch(theme: EditorThemeContribution): EditorSwatch {
  const data = toMonacoTheme(theme);
  const dark = theme.appearance === "dark";
  // The last rule for a token wins in Monaco.
  const color = (token: string) => longHex([...data.rules].reverse().find((r) => r.token === token)?.foreground);
  const foreground = color("") ?? longHex(data.colors["editor.foreground"]) ?? (dark ? "#d4d4d4" : "#000000");
  const accents = SWATCH_TOKENS.map(color).filter((c): c is string => c !== undefined && c !== foreground);
  return {
    background: longHex(data.colors["editor.background"]) ?? (dark ? "#1e1e1e" : "#ffffff"),
    foreground,
    accents: [...new Set(accents)].slice(0, 3),
  };
}
