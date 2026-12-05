import { describe, expect, it } from "vitest";
import type { EditorThemeContribution, ThemeContribution } from "@/lib/protocol";
import { colorThemeRows, editorThemeRows, initialRow, previewFor } from "./picker";
import type { ThemeSelection } from "./preview";

const variant = { colors: {}, editor: {} };
const THEMES: ThemeContribution[] = [
  { id: "muon.themes/muon", extensionId: "muon.themes", title: "Muon", light: variant, dark: variant },
  { id: "acme.paper/paper", extensionId: "acme.paper", title: "Paper", light: variant, dark: null },
];
const editorTheme = (id: string, title: string, appearance: "light" | "dark"): EditorThemeContribution => ({
  id,
  extensionId: id.split("/")[0],
  title,
  appearance,
  format: "monaco",
  theme: {},
});
const EDITOR_THEMES = [editorTheme("muon.themes/muon-dark", "Muon Dark", "dark"), editorTheme("muon.themes/muon-light", "Muon Light", "light")];

const saved: ThemeSelection = { colorTheme: "muon.themes/muon", editorTheme: "auto", appearance: "system" };

describe("colorThemeRows", () => {
  it("lists each theme under every variant it has, Light first, with the one in effect checked", () => {
    const rows = colorThemeRows(THEMES, saved, true);
    expect(rows.map((r) => [r.group, r.label, r.checked])).toEqual([
      ["light", "Muon", false],
      ["light", "Paper", false],
      ["dark", "Muon", true],
    ]);
  });

  it("keeps following the system when a row already matches it, and switches the mode otherwise", () => {
    const rows = colorThemeRows(THEMES, saved, true);
    expect(rows.find((r) => r.group === "dark")?.selection).toEqual({ colorTheme: "muon.themes/muon", appearance: "system" });
    expect(rows.find((r) => r.label === "Paper")?.selection).toEqual({ colorTheme: "acme.paper/paper", appearance: "light" });
  });

  it("gives every row its own value", () => {
    const values = colorThemeRows(THEMES, saved, false).map((r) => r.value);
    expect(new Set(values).size).toBe(values.length);
  });
});

describe("editorThemeRows", () => {
  it("puts Auto first, then the themes by appearance", () => {
    const rows = editorThemeRows(EDITOR_THEMES, saved);
    expect(rows.map((r) => [r.group, r.label, r.checked])).toEqual([
      [null, "Auto", true],
      ["light", "Muon Light", false],
      ["dark", "Muon Dark", false],
    ]);
  });

  it("checks the chosen theme, or Auto when the chosen one's extension is off", () => {
    expect(initialRow(editorThemeRows(EDITOR_THEMES, { ...saved, editorTheme: "muon.themes/muon-dark" }))).toBe("muon.themes/muon-dark");
    expect(initialRow(editorThemeRows(EDITOR_THEMES, { ...saved, editorTheme: "acme.gone/x" }))).toBe("auto");
  });
});

describe("previewFor", () => {
  const rows = editorThemeRows(EDITOR_THEMES, saved);

  it("previews the highlighted theme", () => {
    expect(previewFor(rows, "muon.themes/muon-light")).toEqual({ editorTheme: "muon.themes/muon-light" });
  });

  it("shows the saved look on rows that aren't themes", () => {
    expect(previewFor(rows, "browse")).toBeNull();
    expect(previewFor(rows, "")).toBeNull();
  });
});
