import { describe, expect, it } from "vitest";
import { linksOpenIn, linkTarget } from "./links";

describe("linkTarget", () => {
  it("opens web pages in Muon by default", () => {
    expect(linkTarget("https://example.com", "muon")).toBe("muon");
    expect(linkTarget("http://localhost:5173/", "muon")).toBe("muon");
  });

  it("follows the setting", () => {
    expect(linkTarget("https://example.com", "browser")).toBe("system");
  });

  it("sends ⌘-click to the system browser either way", () => {
    expect(linkTarget("https://example.com", "muon", true)).toBe("system");
    expect(linkTarget("https://example.com", "browser", true)).toBe("system");
  });

  it("always sends other schemes to the system", () => {
    expect(linkTarget("mailto:a@example.com", "muon")).toBe("system");
    expect(linkTarget("tel:+15551234", "muon")).toBe("system");
    expect(linkTarget("file:///Users/me/notes.md", "muon")).toBe("system");
  });

  it("ignores what isn't a URL", () => {
    expect(linkTarget("notes.md", "muon")).toBeNull();
    expect(linkTarget("", "muon")).toBeNull();
  });
});

describe("linksOpenIn", () => {
  it("reads unknown values as the default", () => {
    expect(linksOpenIn("browser")).toBe("browser");
    expect(linksOpenIn("muon")).toBe("muon");
    expect(linksOpenIn(undefined)).toBe("muon");
    expect(linksOpenIn("chrome")).toBe("muon");
  });
});
