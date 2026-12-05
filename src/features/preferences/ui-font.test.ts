import { describe, expect, it } from "vitest";
import { DEFAULT_UI_FONT, uiFontFamily } from "./ui-font";

const FALLBACK = '"Inter Variable", ui-sans-serif, system-ui, -apple-system, sans-serif';

describe("uiFontFamily", () => {
  it("is the shipped Inter for the default and for an empty value", () => {
    expect(uiFontFamily(DEFAULT_UI_FONT)).toBe(FALLBACK);
    expect(uiFontFamily("")).toBe(FALLBACK);
    expect(uiFontFamily("  ")).toBe(FALLBACK);
  });

  it("quotes installed fonts and puts Inter after them", () => {
    expect(uiFontFamily("SF Pro Text")).toBe(`"SF Pro Text", ${FALLBACK}`);
    expect(uiFontFamily("IBM Plex Sans, 'Noto Sans'")).toBe(`"IBM Plex Sans", "Noto Sans", ${FALLBACK}`);
  });

  it("keeps Inter where it is named", () => {
    expect(uiFontFamily("inter, Helvetica")).toBe(`"Inter Variable", "Helvetica", ui-sans-serif, system-ui, -apple-system, sans-serif`);
  });

  it("writes generic families without quotes", () => {
    expect(uiFontFamily("system-ui")).toBe(`system-ui, ${FALLBACK}`);
  });

  it("drops names that could escape the declaration", () => {
    expect(uiFontFamily('Evil"; } body { color: red')).toBe(FALLBACK);
    expect(uiFontFamily("Geneva, url(x)")).toBe(`"Geneva", ${FALLBACK}`);
  });
});
