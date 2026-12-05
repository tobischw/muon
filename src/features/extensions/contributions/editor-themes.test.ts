import { describe, expect, it } from "vitest";
import type { Palette } from "@/features/inspector/monaco/themes";
import type { EditorThemeContribution, JsonValue } from "@/lib/protocol";
import manifest from "../../../../src-tauri/resources/extensions/muon.themes/muon-extension.json";
import muonDark from "../../../../src-tauri/resources/extensions/muon.themes/editor/muon-dark.json";
import muonLight from "../../../../src-tauri/resources/extensions/muon.themes/editor/muon-light.json";
import harbor from "./fixtures/harbor-night.json";
import { AUTO_EDITOR_THEME, editorSwatch, MUON_EDITOR_THEMES, resolveEditorTheme, toMonacoTheme } from "./editor-themes";

const FILES: Record<string, JsonValue> = { "editor/muon-light.json": muonLight as JsonValue, "editor/muon-dark.json": muonDark as JsonValue };

/** muon.themes' editor themes as the engine sends them. */
const MUON: EditorThemeContribution[] = manifest.contributes.editorThemes.map((t) => ({
  id: `muon.themes/${t.id}`,
  extensionId: "muon.themes",
  title: t.title,
  appearance: t.appearance as "light" | "dark",
  format: "monaco",
  theme: FILES[t.path],
}));

const HARBOR: EditorThemeContribution = {
  id: "acme.harbor/night",
  extensionId: "acme.harbor",
  title: "Harbor Night",
  appearance: "dark",
  format: "vscode",
  theme: harbor as unknown as JsonValue,
};

/** Muon's dark palette as it was in code before it moved into muon.themes. */
const DARK: Palette = {
  background: "#121212",
  text: "#e5e5e5",
  strong: "#fafafa",
  comment: "#737373",
  punctuation: "#a1a1a1",
  type: "#d4d4d4",
  string: "#d1b18e",
  number: "#90b5dc",
  lineNumber: "#505050",
  activeLineNumber: "#a1a1a1",
  lineHighlight: "#1a1a1a",
  selection: "#353535",
  inactiveSelection: "#262626",
  guide: "#212121",
  activeGuide: "#353535",
  ink: "#ffffff",
  widget: "#1d1d1d",
  border: "#2a2a2a",
  target: "#f2af48",
  inserted: "#62bb78",
  removed: "#f66d67",
  shadow: "#00000066",
};

const ALL = [...MUON, HARBOR];
const inputs = { editorThemes: ALL, colorThemeId: "muon.themes/muon", palette: undefined };

describe("resolveEditorTheme", () => {
  it("on Auto, is Muon's editor theme for the appearance, through the same path as any other", () => {
    expect(MUON.map((t) => t.id)).toEqual([MUON_EDITOR_THEMES.light, MUON_EDITOR_THEMES.dark]);
    expect(resolveEditorTheme({ ...inputs, choice: AUTO_EDITOR_THEME, dark: true }).data).toEqual(muonDark);
    expect(resolveEditorTheme({ ...inputs, choice: AUTO_EDITOR_THEME, dark: false }).data).toEqual(muonLight);
  });

  it("on Auto, lays the color theme's palette over Muon's editor theme", () => {
    const { data, name } = resolveEditorTheme({ ...inputs, choice: AUTO_EDITOR_THEME, dark: false, colorThemeId: "acme.paper/paper", palette: { background: "#fbf8f1", string: "#7a4b2a" } });
    expect(data.colors["editor.background"]).toBe("#fbf8f1");
    expect(data.colors["editorGutter.background"]).toBe("#fbf8f1");
    expect(data.colors["editor.foreground"]).toBe(muonLight.colors["editor.foreground"]);
    expect(data.rules.filter((r) => r.token === "string").at(-1)?.foreground).toBe("#7a4b2a");
    expect(name).toMatch(/^[a-z0-9-]+$/);
    expect(name).not.toBe(resolveEditorTheme({ ...inputs, choice: AUTO_EDITOR_THEME, dark: false }).name);
  });

  it("uses a chosen theme as is, in light and dark mode alike, without the color theme's palette", () => {
    const palette = { background: "#fbf8f1" };
    const light = resolveEditorTheme({ ...inputs, choice: HARBOR.id, dark: false, palette });
    expect(light).toEqual(resolveEditorTheme({ ...inputs, choice: HARBOR.id, dark: true }));
    expect(light.data.colors["editor.background"]).toBe("#0f1419");
    expect(light.name).toMatch(/^[a-z0-9-]+$/);
  });

  it("falls back to Auto when the chosen theme's extension is off, and to Monaco's own when muon.themes is", () => {
    expect(resolveEditorTheme({ ...inputs, choice: "acme.gone/x", dark: true }).data).toEqual(muonDark);
    expect(resolveEditorTheme({ ...inputs, editorThemes: [], choice: AUTO_EDITOR_THEME, dark: true }).data).toEqual({ base: "vs-dark", inherit: true, rules: [], colors: {} });
  });
});

describe("toMonacoTheme", () => {
  it("passes a Monaco theme through, with every color as six or eight digits", () => {
    const theme = toMonacoTheme({
      ...HARBOR,
      format: "monaco",
      theme: { base: "vs", rules: [{ token: "comment", foreground: "888", fontStyle: "italic" }, { token: 3 }], colors: { "editor.foreground": "#333", "editor.background": "#fafafa" } },
    });
    expect(theme).toEqual({
      base: "vs",
      inherit: true,
      rules: [{ token: "comment", foreground: "#888888", fontStyle: "italic" }],
      colors: { "editor.foreground": "#333333", "editor.background": "#fafafa" },
    });
  });

  it("converts a VS Code theme once per contribution", () => {
    expect(toMonacoTheme(HARBOR)).toBe(toMonacoTheme(HARBOR));
  });
});

describe("the editor palette", () => {
  it("is exactly what Muon's own editor theme is made of, so a palette override reads the same", () => {
    const overlay = resolveEditorTheme({ ...inputs, editorThemes: [], choice: AUTO_EDITOR_THEME, dark: true, palette: DARK }).data;
    for (const [id, color] of Object.entries(overlay.colors)) expect(muonDark.colors).toHaveProperty([id], color);
    for (const rule of overlay.rules) expect(muonDark.rules).toContainEqual(rule);
  });
});

describe("editorSwatch", () => {
  it("shows the background, text color and a few distinct token colors", () => {
    expect(editorSwatch(HARBOR)).toEqual({ background: "#0f1419", foreground: "#c9d1d9", accents: ["#d8a0f0", "#a5d6a7", "#f2a272"] });
    expect(editorSwatch(MUON[0]).background).toBe("#ffffff");
  });
});
