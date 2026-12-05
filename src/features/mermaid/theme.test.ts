import { describe, expect, it } from "vitest";
import { FONT_FAMILY, THEME_TOKENS, mermaidConfig, palette, themeCSS, themeVariables, type ThemeTokens } from "./theme";

// As in index.css.
const LIGHT: ThemeTokens = { background: "oklch(1 0 0)", foreground: "oklch(0.145 0 0)", "muted-foreground": "oklch(0.556 0 0)", "ui-font": "" };
const DARK: ThemeTokens = { background: "oklch(0.18 0 0)", foreground: "oklch(0.985 0 0)", "muted-foreground": "oklch(0.708 0 0)", "ui-font": "" };

const HEX = /^#[\da-f]{6}$/;
const brightness = (hex: string) => parseInt(hex.slice(1, 3), 16);

describe("palette", () => {
  it("reads every token it is given", () => {
    expect(Object.keys(LIGHT).sort()).toEqual([...THEME_TOKENS].sort());
  });

  it("steps from the background toward the text", () => {
    for (const tokens of [LIGHT, DARK]) {
      const { background, surface, surfaceStrong, faint, stroke, line, text } = palette(tokens);
      const steps = [background, surface, surfaceStrong, faint, stroke, line, text].map(brightness);
      const toward = Math.sign(steps[6] - steps[0]);
      for (let i = 1; i < steps.length; i++) expect(Math.sign(steps[i] - steps[i - 1])).toBe(toward);
    }
  });

  it("matches the app's dark background", () => {
    expect(palette(DARK).background).toBe("#121212");
    expect(palette(DARK).text).toBe("#fafafa");
  });
});

describe("themeVariables", () => {
  it("hands Mermaid only hex colors it can mix", () => {
    const vars = themeVariables(palette(DARK), true);
    const colors = Object.entries(vars).filter(([key, value]) => typeof value === "string" && /color|bkg|border|^(pie|cScale)\d/i.test(key));
    expect(colors.length).toBeGreaterThan(30);
    for (const [key, value] of colors) expect([key, value]).toEqual([key, expect.stringMatching(HEX)]);
  });

  it("is flat: no gradient, no shadow, thin strokes", () => {
    const vars = themeVariables(palette(LIGHT), false);
    expect(vars).toMatchObject({ darkMode: false, useGradient: false, dropShadow: "none", strokeWidth: 1 });
    expect(vars.fontFamily).toBe(FONT_FAMILY);
  });

  it("uses the interface font when one is set", () => {
    const config = mermaidConfig({ ...LIGHT, "ui-font": '"SF Pro Text", "Inter Variable"' }, false);
    expect(config.fontFamily).toBe('"SF Pro Text", "Inter Variable"');
    expect(config.themeVariables?.fontFamily).toBe('"SF Pro Text", "Inter Variable"');
  });

  it("shades charts in grays, not hues", () => {
    const vars = themeVariables(palette(LIGHT), false);
    for (const key of ["pie1", "pie2", "pie7", "cScale0", "cScale11"]) {
      const [r, g, b] = [1, 3, 5].map((i) => String(vars[key]).slice(i, i + 2));
      expect(r === g && g === b).toBe(true);
    }
  });
});

describe("themeCSS", () => {
  it("cuts edge labels out of the lines with the background and drops shadows", () => {
    const css = themeCSS(palette(DARK));
    expect(css).toContain("background-color: #121212");
    expect(css).toContain("filter: none");
  });
});

describe("mermaidConfig", () => {
  it("renders strictly on the base theme, with sizes for each diagram", () => {
    const config = mermaidConfig(LIGHT, false);
    expect(config).toMatchObject({ securityLevel: "strict", theme: "base", look: "neo", startOnLoad: false });
    expect(config.sequence?.mirrorActors).toBe(false);
    expect(config.gantt?.axisFormat).toBeTruthy();
  });

  it("differs by theme, so a switch re-initializes Mermaid", () => {
    expect(JSON.stringify(mermaidConfig(LIGHT, false))).not.toBe(JSON.stringify(mermaidConfig(DARK, true)));
  });
});
