// VS Code color themes for Monaco. Monaco is VS Code's editor, so workbench colors (`editor.*`,
// diff colors, widgets) carry over by id. Token colors don't: VS Code colors TextMate scopes,
// while Monaco's languages are Monarch grammars that emit a few dozen coarse tokens. So each
// Monarch token gets the color the theme would give a representative TextMate scope, resolved
// the way VS Code does (the most specific matching selector wins, later rules break ties).
//
// What's lossy:
// - Monarch can't tell function names, properties, parameters or classes in most languages
//   apart from other identifiers, so `entity.name.function`, `variable.parameter`,
//   `support.type.property-name` and the like only show where a language has a matching token
//   (built-in functions as `predefined`, PascalCase types in TypeScript as `type.identifier`).
// - Descendant (`meta.tag string`) and exclusion (`-comment`) selectors need a scope stack
//   Monaco doesn't have, so those rules are skipped.
// - `semanticTokenColors` and `semanticHighlighting` are ignored (no semantic tokens here).
// - `background` on token rules is ignored, as VS Code itself does.
// - Workbench colors outside the editor (activity bar, sidebar, tabs, terminal) are dropped.
// Pure.
import type { editor } from "monaco-editor";
import type { JsonValue, ThemeAppearance } from "@/lib/protocol";

/** Each Monarch token Muon's languages emit, with TextMate scopes to color it like, best first. */
const TOKEN_SCOPES: [token: string, scopes: string[]][] = [
  ["comment", ["comment.line", "comment"]],
  ["comment.doc", ["comment.block.documentation", "comment.block", "comment"]],
  ["string", ["string.quoted.double", "string.quoted", "string"]],
  ["string.escape", ["constant.character.escape"]],
  ["string.link", ["markup.underline.link", "string.other.link"]],
  ["string.key.json", ["support.type.property-name.json", "support.type.property-name"]],
  ["string.value.json", ["string.quoted.double.json", "string"]],
  ["regexp", ["string.regexp"]],
  ["number", ["constant.numeric"]],
  ["constant", ["constant.language", "constant"]],
  ["constants", ["constant.language", "constant"]],
  ["keyword", ["keyword.control", "keyword", "storage.type"]],
  ["keyword.type", ["support.type.primitive", "storage.type", "keyword"]],
  ["keyword.json", ["constant.language.json", "constant.language"]],
  ["keyword.md", ["markup.heading", "entity.name.section"]],
  ["operator", ["keyword.operator"]],
  ["operators", ["keyword.operator"]],
  ["delimiter", ["punctuation.separator", "punctuation"]],
  ["type", ["entity.name.type", "support.type"]],
  ["type.identifier", ["entity.name.type.class", "entity.name.class", "entity.name.type"]],
  ["identifier", ["variable.other.readwrite", "variable"]],
  ["variable", ["variable.other", "variable"]],
  ["variable.predefined", ["variable.language", "support.variable"]],
  ["predefined", ["support.function", "entity.name.function"]],
  ["annotation", ["entity.name.function.decorator", "meta.decorator", "storage.type.annotation"]],
  ["namespace", ["entity.name.namespace", "entity.name.module"]],
  ["tag", ["entity.name.tag"]],
  ["metatag", ["entity.name.tag"]],
  ["attribute.name", ["entity.other.attribute-name"]],
  ["attribute.value", ["string.quoted.double.html", "string.quoted", "string"]],
  ["emphasis", ["markup.italic"]],
  ["strong", ["markup.bold"]],
  ["invalid", ["invalid.illegal", "invalid"]],
];

/** Workbench color ids Monaco reads; the rest of a VS Code theme styles VS Code's own chrome. */
const EDITOR_COLOR = /^(editor|diffEditor|scrollbar|minimap|widget\.|input|list\.|peekView|quickInput|focusBorder$|foreground$)/;

/** VS Code's defaults when a theme leaves the editor text color out. */
const DEFAULT_FOREGROUND: Record<ThemeAppearance, string> = { light: "#000000", dark: "#d4d4d4" };

interface Style {
  foreground?: string;
  fontStyle?: string;
}

interface Rule extends Style {
  /** Plain scope selectors, e.g. "string.quoted"; at most one level of comma-separated alternatives. */
  selectors: string[];
}

type JsonObject = { [key: string]: JsonValue };

function isObject(value: JsonValue | undefined): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** `#rgb`/`#rgba`/`#rrggbb`/`#rrggbbaa` as six or eight digits (Monaco's token colors need them), or undefined. */
export function longHex(value: JsonValue | undefined): string | undefined {
  if (typeof value !== "string") return undefined;
  const hex = value.trim().replace(/^#/, "");
  if (!/^([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(hex)) return undefined;
  const long = hex.length <= 4 ? [...hex].map((c) => c + c).join("") : hex;
  return `#${long.toLowerCase()}`;
}

function fontStyle(value: JsonValue | undefined): string | undefined {
  if (typeof value !== "string") return undefined;
  return value
    .split(/\s+/)
    .filter((word) => ["italic", "bold", "underline", "strikethrough"].includes(word))
    .join(" ");
}

/** Selectors a context-free scope can match: descendant and exclusion selectors can't. */
function plainSelectors(scope: JsonValue | undefined): string[] {
  const list = typeof scope === "string" ? scope.split(",") : Array.isArray(scope) ? scope.filter((s) => typeof s === "string") : [];
  return list.map((s) => s.trim()).filter((s) => s !== "" && !/\s/.test(s) && !s.startsWith("-"));
}

function parseRules(tokenColors: JsonValue | undefined): { rules: Rule[]; global: Style } {
  const rules: Rule[] = [];
  let global: Style = {};
  for (const entry of Array.isArray(tokenColors) ? tokenColors : []) {
    if (!isObject(entry) || !isObject(entry.settings)) continue;
    const style: Style = { foreground: longHex(entry.settings.foreground), fontStyle: fontStyle(entry.settings.fontStyle) };
    // A rule without a scope sets the defaults, as in the old .tmTheme format.
    if (entry.scope === undefined) global = { ...global, ...defined(style) };
    else rules.push({ selectors: plainSelectors(entry.scope), ...style });
  }
  return { rules, global };
}

function defined(style: Style): Style {
  return Object.fromEntries(Object.entries(style).filter(([, v]) => v !== undefined));
}

/** How specifically `selector` matches `scope`: its segment count, or 0 when it doesn't match. */
function specificity(selector: string, scope: string): number {
  return scope === selector || scope.startsWith(`${selector}.`) ? selector.split(".").length : 0;
}

/** The style VS Code would give `scope`: each property from the most specific rule that sets it. */
function styleFor(rules: readonly Rule[], scope: string): Style {
  const best: { [K in keyof Style]?: number } = {};
  const style: Style = {};
  for (const rule of rules) {
    const score = Math.max(0, ...rule.selectors.map((s) => specificity(s, scope)));
    if (score === 0) continue;
    for (const key of ["foreground", "fontStyle"] as const) {
      if (rule[key] !== undefined && score >= (best[key] ?? 0)) {
        style[key] = rule[key];
        best[key] = score;
      }
    }
  }
  return style;
}

function base(type: JsonValue | undefined, appearance: ThemeAppearance): editor.BuiltinTheme {
  switch (type) {
    case "hc":
    case "hcDark":
    case "hc-black":
      return "hc-black";
    case "hcLight":
    case "hc-light":
      return "hc-light";
    default:
      return appearance === "dark" ? "vs-dark" : "vs";
  }
}

/** A VS Code color theme as Monaco theme data. */
export function convertVsCodeTheme(theme: JsonValue, appearance: ThemeAppearance): editor.IStandaloneThemeData {
  const source = isObject(theme) ? theme : {};
  const { rules, global } = parseRules(source.tokenColors);

  const colors: editor.IColors = {};
  for (const [id, value] of Object.entries(isObject(source.colors) ? source.colors : {})) {
    const color = longHex(value);
    if (color && EDITOR_COLOR.test(id)) colors[id] = color;
  }
  const foreground = colors["editor.foreground"] ?? global.foreground ?? DEFAULT_FOREGROUND[appearance];
  colors["editor.foreground"] = foreground;

  const tokenRules: editor.ITokenThemeRule[] = [{ token: "", foreground }];
  for (const [token, scopes] of TOKEN_SCOPES) {
    const style = scopes.map((scope) => styleFor(rules, scope)).find((s) => s.foreground !== undefined || s.fontStyle !== undefined);
    if (style) tokenRules.push({ token, ...defined(style) });
  }
  // Not inherited: a token the theme doesn't color shows in its text color, as in VS Code,
  // rather than in Monaco's own defaults. Workbench colors it leaves out use VS Code's defaults.
  return { base: base(source.type, appearance), inherit: false, rules: tokenRules, colors };
}
