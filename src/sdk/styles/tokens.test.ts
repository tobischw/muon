// muon.css must declare every design token the app declares, in both themes, so extension UI
// can't drift from the app. It reads the built file: run `pnpm build:sdk` after changing tokens.
import { describe, expect, it } from "vitest";
import { readText } from "./read-file";

const read = (path: string) => readText(path, import.meta.url);

/** Custom properties declared in rules whose selector is exactly `selector`. */
function declared(css: string, selector: string): Set<string> {
  const names = new Set<string>();
  const blocks = /([^{}]*)\{([^{}]*)\}/g;
  for (const [, sel, body] of css.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(blocks)) {
    // A preceding at-rule statement (`@custom-variant …;`) isn't part of the selector.
    if (sel.split(";").pop()!.trim() !== selector) continue;
    for (const [, name] of body.matchAll(/(--[\w-]+)\s*:/g)) names.add(name);
  }
  return names;
}

describe("muon.css tokens", () => {
  const tokensCss = read("../../styles/tokens.css");

  it.each([":root", ":root.dark"])("declares every %s token from tokens.css", (selector) => {
    const expected = declared(tokensCss, selector);
    expect(expected.size).toBeGreaterThan(20);
    const missing = [...expected].filter((name) => !declared(read("../../../src-tauri/extension-sdk/muon.css"), selector).has(name));
    expect(missing, `muon.css is out of date; run pnpm build:sdk`).toEqual([]);
  });

  it("is what the app imports", () => {
    expect(read("../../index.css")).toContain('@import "./styles/tokens.css";');
    expect(read("./muon.css")).toContain('@import "../../styles/tokens.css";');
  });
});
