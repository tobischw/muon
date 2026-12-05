import { describe, expect, it } from "vitest";
import { mix, toHex } from "./color";

describe("toHex", () => {
  it("converts the app's oklch grays", () => {
    expect(toHex("oklch(1 0 0)")).toBe("#ffffff");
    expect(toHex("oklch(0 0 0)")).toBe("#000000");
    expect(toHex(" oklch(0.145 0 0) ")).toBe("#0a0a0a");
    expect(toHex("oklch(0.18 0 0)")).toBe("#121212");
  });

  it("converts chromatic colors and percent forms", () => {
    expect(toHex("oklch(0.628 0.2577 29.23)")).toBe("#ff0000");
    expect(toHex("oklch(62.8% 64.4% 29.23deg)")).toBe("#ff0000");
  });

  it("lays translucent colors over the given background", () => {
    expect(toHex("oklch(1 0 0 / 10%)", "#000000")).toBe("#1a1a1a");
    expect(toHex("oklch(0 0 0 / 0.5)", "#ffffff")).toBe("#808080");
  });

  it("passes other colors through", () => {
    expect(toHex("#123456")).toBe("#123456");
    expect(toHex("white")).toBe("white");
  });
});

describe("mix", () => {
  it("lays one hex color over another", () => {
    expect(mix("#ffffff", "#000000", 0.5)).toBe("#808080");
    expect(mix("#ff0000", "#0000ff", 0.25)).toBe("#4000bf");
  });

  it("keeps the ends", () => {
    expect(mix("#123456", "#abcdef", 1)).toBe("#123456");
    expect(mix("#123456", "#abcdef", 0)).toBe("#abcdef");
  });
});
