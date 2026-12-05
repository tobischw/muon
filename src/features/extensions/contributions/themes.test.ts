import { describe, expect, it } from "vitest";
import type { ThemeContribution } from "@/lib/protocol";
import { editorPalette, themeToShow, themeVariant, tokenProperties, type ShownTheme } from "./themes";

const PAPER: ThemeContribution = {
  id: "acme.paper/paper",
  extensionId: "acme.paper",
  title: "Paper",
  light: { colors: { background: "#fbf8f1", foreground: "oklch(0.2 0 0)" }, editor: { background: "#fbf8f1" } },
  dark: null,
};

describe("theme tokens", () => {
  it("turns valid colors into CSS custom properties", () => {
    expect(tokenProperties(PAPER.light)).toEqual([
      ["--background", "#fbf8f1"],
      ["--foreground", "oklch(0.2 0 0)"],
    ]);
  });

  it("drops anything that could inject CSS, and unknown tokens", () => {
    const colors = {
      background: "red; } body { display: none",
      foreground: "url(https://evil.dev/x.png)",
      border: "var(--primary)",
      ring: "rgb(1 2 3 / 50%)",
      "font-family": "#000",
    };
    expect(tokenProperties({ colors: colors as Record<string, string>, editor: {} })).toEqual([["--ring", "rgb(1 2 3 / 50%)"]]);
  });

  it("uses the variant for the appearance, falling back to Muon's tokens when it has none", () => {
    expect(themeVariant(PAPER, false)).toBe(PAPER.light);
    expect(themeVariant(PAPER, true)).toBeNull();
    expect(themeVariant(undefined, false)).toBeNull();
  });
});

describe("editorPalette", () => {
  it("keeps hex colors only", () => {
    const variant = { colors: {}, editor: { background: "#fbf8f1", text: "red", shadow: "#0000000f" } };
    expect(editorPalette(variant)).toEqual({ background: "#fbf8f1", shadow: "#0000000f" });
    expect(editorPalette(null)).toBeUndefined();
  });
});

describe("Muon's own theme", () => {
  it("is an ordinary contribution whose every value passes the same checks", async () => {
    const { default: manifest } = await import("../../../../src-tauri/resources/extensions/muon.themes/muon-extension.json");
    const [theme] = manifest.contributes.themes;
    for (const variant of [theme.light, theme.dark]) {
      expect(tokenProperties({ colors: variant.colors, editor: {} })).toHaveLength(Object.keys(variant.colors).length);
    }
  });
});

describe("themeToShow", () => {
  const MUON = { ...PAPER, id: "muon.themes/muon", extensionId: "muon.themes", title: "Muon" };
  const before = [MUON];
  const after = [MUON, PAPER];
  const show = (steps: [readonly ThemeContribution[] | null, string | null][]) =>
    steps.reduce<ShownTheme<ThemeContribution> | null>((shown, [contributions, selected]) => themeToShow(contributions, selected, shown), null)?.theme?.id;

  it("shows the selected theme", () => {
    expect(show([[after, PAPER.id]])).toBe(PAPER.id);
  });

  it("keeps the current look while a newly selected theme is on its way, then applies it", () => {
    // Chosen before the refreshed contributions arrive: no flash of the default in between.
    expect(show([[before, MUON.id], [before, PAPER.id]])).toBe(MUON.id);
    expect(show([[before, MUON.id], [before, PAPER.id], [after, PAPER.id]])).toBe(PAPER.id);
    // Before anything has loaded.
    expect(show([[null, PAPER.id]])).toBeUndefined();
    expect(show([[null, PAPER.id], [after, PAPER.id]])).toBe(PAPER.id);
  });

  it("drops a theme whose extension turned off, for Muon's own look", () => {
    expect(show([[after, PAPER.id], [before, PAPER.id]])).toBeUndefined();
    expect(show([[before, MUON.id], [before, PAPER.id], [[MUON], PAPER.id]])).toBeUndefined();
  });

  it("shows nothing for a setting that names no theme (the editor's Auto)", () => {
    expect(show([[after, PAPER.id], [after, null]])).toBeUndefined();
  });
});
