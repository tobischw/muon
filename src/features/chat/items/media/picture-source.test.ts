import { describe, expect, it } from "vitest";
import { firstSrcsetUrl, pickPictureSrc } from "./picture-source";

const hero = [
  { media: "(prefers-color-scheme: dark)", srcSet: "docs/images/hero-dark.png" },
  { media: "(prefers-color-scheme: light)", srcSet: "docs/images/hero-light.png" },
];

describe("pickPictureSrc", () => {
  it("follows the app's theme", () => {
    expect(pickPictureSrc(hero, "fallback.png", true)).toBe("docs/images/hero-dark.png");
    expect(pickPictureSrc(hero, "fallback.png", false)).toBe("docs/images/hero-light.png");
  });

  it("falls back to the img", () => {
    expect(pickPictureSrc([hero[0]], "fallback.png", false)).toBe("fallback.png");
    expect(pickPictureSrc([{ media: "(min-width: 600px)", srcSet: "wide.png" }], "fallback.png", true)).toBe("fallback.png");
    expect(pickPictureSrc([], undefined, true)).toBeUndefined();
  });

  it("takes a source with no media query", () => {
    expect(pickPictureSrc([{ srcSet: "any.png 1x, any@2x.png 2x" }], "fallback.png", true)).toBe("any.png");
  });

  it("drops unsafe URLs", () => {
    expect(pickPictureSrc([{ srcSet: "javascript:alert(1)" }], undefined, true)).toBeUndefined();
    expect(pickPictureSrc([{ srcSet: "data:image/svg+xml,<svg/>" }], undefined, true)).toBeUndefined();
  });
});

describe("firstSrcsetUrl", () => {
  it("reads the first candidate's URL", () => {
    expect(firstSrcsetUrl(" a.png 1x, b.png 2x")).toBe("a.png");
    expect(firstSrcsetUrl("a.png, b.png")).toBe("a.png");
    expect(firstSrcsetUrl("a,b.png 2x")).toBe("a,b.png");
    expect(firstSrcsetUrl("  ")).toBeUndefined();
  });
});
