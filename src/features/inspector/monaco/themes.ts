// The editor palette: about twenty colors a color theme may set (its `editor` block) instead of
// shipping a whole editor theme. Muon's own editor themes (muon.themes) are this palette written
// out in full; a color theme's palette is laid over the editor theme on "Auto". Pure.
import type { editor } from "monaco-editor";

/** Every editor color a color theme can set (hex only). */
export interface Palette {
  background: string;
  text: string;
  strong: string;
  comment: string;
  punctuation: string;
  type: string;
  string: string;
  number: string;
  lineNumber: string;
  activeLineNumber: string;
  lineHighlight: string;
  selection: string;
  inactiveSelection: string;
  guide: string;
  activeGuide: string;
  /** Black or white: the base for translucent overlays (sliders, fills, bracket matches). */
  ink: string;
  widget: string;
  border: string;
  target: string;
  inserted: string;
  removed: string;
  shadow: string;
}

type Key = keyof Palette;

/** The token rules each palette key colors (Monarch token names, matched by prefix). */
const RULES: [token: string, key: Key, fontStyle?: string][] = [
  ["", "text"],
  ["keyword", "strong", "bold"],
  ["tag", "strong"],
  ["comment", "comment", "italic"],
  ["string", "string"],
  ["string.key.json", "text"],
  ["attribute.value", "string"],
  ["regexp", "string"],
  ["number", "number"],
  ["constant", "number"],
  ["type", "type"],
  ["attribute.name", "type"],
  ["identifier", "text"],
  ["delimiter", "punctuation"],
  ["operator", "punctuation"],
  ["annotation", "comment"],
  ["metatag", "comment"],
  ["invalid", "removed"],
];

/** The workbench colors each palette key sets, some as a translucent overlay (opacity 0–1). */
const COLORS: [id: string, key: Key, opacity?: number][] = [
  ["editor.background", "background"],
  ["editor.foreground", "text"],
  ["editorGutter.background", "background"],
  ["editorLineNumber.foreground", "lineNumber"],
  ["editorLineNumber.activeForeground", "activeLineNumber"],
  ["editorCursor.foreground", "strong"],
  ["editor.lineHighlightBackground", "lineHighlight"],
  ["editor.selectionBackground", "selection"],
  ["editor.inactiveSelectionBackground", "inactiveSelection"],
  ["editor.selectionHighlightBackground", "ink", 0.05],
  ["editor.wordHighlightBackground", "ink", 0.05],
  ["editor.wordHighlightStrongBackground", "ink", 0.07],
  ["editor.rangeHighlightBackground", "target", 0.14],
  ["editorIndentGuide.background1", "guide"],
  ["editorIndentGuide.activeBackground1", "activeGuide"],
  ["editorBracketMatch.background", "ink", 0.05],
  ["editorGutter.foldingControlForeground", "lineNumber"],
  ["scrollbarSlider.background", "ink", 0.08],
  ["scrollbarSlider.hoverBackground", "ink", 0.14],
  ["scrollbarSlider.activeBackground", "ink", 0.2],
  ["editorStickyScroll.background", "background"],
  ["editorStickyScrollHover.background", "lineHighlight"],
  ["editorStickyScroll.border", "border"],
  ["editorWidget.background", "widget"],
  ["editorWidget.border", "border"],
  ["diffEditor.insertedLineBackground", "inserted", 0.08],
  ["diffEditor.insertedTextBackground", "inserted", 0.18],
  ["diffEditorGutter.insertedLineBackground", "inserted", 0.08],
  ["diffEditor.removedLineBackground", "removed", 0.08],
  ["diffEditor.removedTextBackground", "removed", 0.18],
  ["diffEditorGutter.removedLineBackground", "removed", 0.08],
  ["diffEditor.diagonalFill", "ink", 0.05],
  ["diffEditor.border", "border"],
  ["diffEditor.unchangedRegionBackground", "lineHighlight"],
  ["diffEditor.unchangedRegionForeground", "lineNumber"],
  ["diffEditor.unchangedRegionShadow", "shadow"],
];

/** `hex` (#rrggbb) at `opacity`, as Monaco's #rrggbbaa. */
function alpha(hex: string, opacity: number): string {
  return hex.slice(0, 7) + Math.round(opacity * 255).toString(16).padStart(2, "0");
}

/** `theme` with the given palette colors laid over it; keys the palette leaves out keep the theme's. */
export function withPalette(theme: editor.IStandaloneThemeData, palette: Partial<Palette>): editor.IStandaloneThemeData {
  const rules: editor.ITokenThemeRule[] = [];
  for (const [token, key, fontStyle] of RULES) {
    const color = palette[key];
    if (color) rules.push(fontStyle ? { token, foreground: color, fontStyle } : { token, foreground: color });
  }
  const colors: editor.IColors = {};
  for (const [id, key, opacity] of COLORS) {
    const color = palette[key];
    if (color) colors[id] = opacity === undefined ? color : alpha(color, opacity);
  }
  // Later rules for the same token win in Monaco, so appending is enough.
  return { ...theme, rules: [...theme.rules, ...rules], colors: { ...theme.colors, ...colors } };
}
