import { describe, expect, it } from "vitest";
import { readText } from "@/sdk/styles/read-file";
import { THEME_TOKENS } from "./theme";

describe("THEME_TOKENS", () => {
  it("lists every token the app declares, so frames get them all", () => {
    const css = readText("../../../styles/tokens.css", import.meta.url).replace(/\/\*[\s\S]*?\*\//g, "");
    const root = /(^|\n):root\s*\{([^}]*)\}/.exec(css)?.[2] ?? "";
    const declared = [...root.matchAll(/--([\w-]+)\s*:/g)].map(([, name]) => name);
    expect(declared.length).toBeGreaterThan(20);
    expect([...THEME_TOKENS].sort()).toEqual([...new Set(declared)].sort());
  });
});
