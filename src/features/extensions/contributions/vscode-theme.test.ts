import { describe, expect, it } from "vitest";
import type { editor } from "monaco-editor";
import type { JsonValue } from "@/lib/protocol";
import harbor from "./fixtures/harbor-night.json";
import meadow from "./fixtures/meadow-light.json";
import { convertVsCodeTheme, longHex } from "./vscode-theme";

/** Monaco's own token color pattern: anything else throws when the theme is set. */
const MONACO_TOKEN_COLOR = /^#?[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/;

function rule(theme: editor.IStandaloneThemeData, token: string): editor.ITokenThemeRule | undefined {
  return theme.rules.find((r) => r.token === token);
}

describe("longHex", () => {
  it("expands short hex and lowercases, and rejects anything else", () => {
    expect(longHex("#ABC")).toBe("#aabbcc");
    expect(longHex("#abcd")).toBe("#aabbccdd");
    expect(longHex("#264f7880")).toBe("#264f7880");
    expect(longHex("264f78")).toBe("#264f78");
    expect(longHex("red")).toBeUndefined();
    expect(longHex("#12")).toBeUndefined();
    expect(longHex(null)).toBeUndefined();
  });
});

describe("a dark VS Code theme (Harbor Night)", () => {
  const theme = convertVsCodeTheme(harbor as unknown as JsonValue, "dark");

  it("keeps the editor's workbench colors by id and drops VS Code's own chrome", () => {
    expect(theme.colors["editor.background"]).toBe("#0f1419");
    expect(theme.colors["editor.selectionBackground"]).toBe("#264f7880");
    expect(theme.colors["diffEditor.insertedTextBackground"]).toBe("#2ea04333");
    expect(theme.colors["scrollbarSlider.background"]).toBe("#ffffff14");
    for (const id of ["activityBar.background", "sideBar.background", "statusBar.background", "terminal.ansiRed", "tab.activeBackground"]) {
      expect(theme.colors).not.toHaveProperty(id);
    }
  });

  it("is a dark theme that doesn't inherit Monaco's own token colors", () => {
    expect(theme.base).toBe("vs-dark");
    expect(theme.inherit).toBe(false);
    expect(theme.rules[0]).toEqual({ token: "", foreground: "#c9d1d9" });
  });

  it("colors each Monarch token like its TextMate scope", () => {
    expect(rule(theme, "comment")).toEqual({ token: "comment", foreground: "#5c6773", fontStyle: "italic" });
    expect(rule(theme, "string")?.foreground).toBe("#a5d6a7");
    expect(rule(theme, "string.escape")?.foreground).toBe("#7fd1c7");
    expect(rule(theme, "regexp")?.foreground).toBe("#95e6cb");
    expect(rule(theme, "number")?.foreground).toBe("#f2a272");
    expect(rule(theme, "operator")?.foreground).toBe("#89ddff");
    expect(rule(theme, "delimiter")?.foreground).toBe("#8b949e");
    expect(rule(theme, "type")?.foreground).toBe("#ffcb6b");
    expect(rule(theme, "type.identifier")?.foreground).toBe("#ffcb6b");
    expect(rule(theme, "predefined")?.foreground).toBe("#82aaff");
    expect(rule(theme, "variable.predefined")).toEqual({ token: "variable.predefined", foreground: "#ff7a85", fontStyle: "italic" });
    expect(rule(theme, "tag")?.foreground).toBe("#ff7a85");
    expect(rule(theme, "attribute.name")).toEqual({ token: "attribute.name", foreground: "#ffcb6b", fontStyle: "italic" });
    expect(rule(theme, "keyword.md")).toEqual({ token: "keyword.md", foreground: "#82aaff", fontStyle: "bold" });
    expect(rule(theme, "strong")).toEqual({ token: "strong", fontStyle: "bold" });
    expect(rule(theme, "string.link")?.foreground).toBe("#7fd1c7");
    expect(rule(theme, "invalid")?.foreground).toBe("#ff5370");
  });

  it("prefers the more specific selector: keyword.control over keyword", () => {
    expect(rule(theme, "keyword")).toEqual({ token: "keyword", foreground: "#d8a0f0", fontStyle: "italic" });
  });

  it("skips descendant and exclusion selectors, which need a scope stack", () => {
    expect(theme.rules.map((r) => r.foreground)).not.toContain("#ffffff");
  });

  it("writes only token colors Monaco accepts", () => {
    for (const r of theme.rules) if (r.foreground) expect(r.foreground).toMatch(MONACO_TOKEN_COLOR);
  });
});

describe("a light VS Code theme (Meadow Light)", () => {
  const theme = convertVsCodeTheme(meadow as unknown as JsonValue, "light");

  it("expands short hex, which Monaco's token colors can't take", () => {
    expect(theme.colors["editor.foreground"]).toBe("#333333");
    expect(theme.rules[0]).toEqual({ token: "", foreground: "#333333" });
    expect(rule(theme, "delimiter")?.foreground).toBe("#999999");
    expect(theme.colors).not.toHaveProperty("panel.background");
  });

  it("falls back to storage.type for keywords when the theme has no keyword rule", () => {
    expect(rule(theme, "keyword")).toEqual({ token: "keyword", foreground: "#3a5f8f", fontStyle: "bold" });
  });

  it("lets the later of two equally specific rules win, an empty fontStyle included", () => {
    expect(rule(theme, "type")).toEqual({ token: "type", foreground: "#8c6a1c", fontStyle: "" });
  });

  it("uses doc-comment and JSON key scopes where Monarch has the tokens", () => {
    expect(rule(theme, "comment.doc")).toEqual({ token: "comment.doc", foreground: "#6f8a5c", fontStyle: "italic" });
    expect(rule(theme, "string.key.json")?.foreground).toBe("#3a5f8f");
  });

  it("leaves out tokens the theme doesn't color, so they show in its text color", () => {
    expect(rule(theme, "tag")).toBeUndefined();
    expect(rule(theme, "invalid")).toBeUndefined();
  });
});

describe("edge cases", () => {
  it("takes the base from `type`, high contrast included, else from the declared appearance", () => {
    expect(convertVsCodeTheme({ type: "hc", colors: {} }, "dark").base).toBe("hc-black");
    expect(convertVsCodeTheme({ type: "hcLight", colors: {} }, "light").base).toBe("hc-light");
    expect(convertVsCodeTheme({ colors: {} }, "light").base).toBe("vs");
  });

  it("uses VS Code's default text color when the theme sets none", () => {
    expect(convertVsCodeTheme({ tokenColors: [] }, "dark").rules[0]).toEqual({ token: "", foreground: "#d4d4d4" });
    expect(convertVsCodeTheme({ tokenColors: [] }, "light").colors["editor.foreground"]).toBe("#000000");
  });

  it("takes the default text color from a scopeless rule when colors has none", () => {
    const theme = convertVsCodeTheme({ tokenColors: [{ settings: { foreground: "#abcdef" } }] }, "dark");
    expect(theme.rules[0]).toEqual({ token: "", foreground: "#abcdef" });
  });

  it("ignores malformed entries rather than throwing", () => {
    const theme = convertVsCodeTheme({ colors: { "editor.background": "teal" }, tokenColors: [null, "x", { scope: "comment" }, { scope: 3, settings: { foreground: "#111111" } }] }, "dark");
    expect(theme.colors).not.toHaveProperty("editor.background");
    expect(rule(theme, "comment")).toBeUndefined();
  });
});
