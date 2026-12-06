import { describe, expect, it } from "vitest";
import { isExternalRef, resolveRelative } from "./relative-path";

describe("resolveRelative", () => {
  it("resolves against the markdown file's folder", () => {
    expect(resolveRelative("README.md", "docs/images/hero-dark.png")).toBe("docs/images/hero-dark.png");
    expect(resolveRelative("docs/guide/intro.md", "./shot.png")).toBe("docs/guide/shot.png");
    expect(resolveRelative("docs/guide/intro.md", "../images/a.png")).toBe("docs/images/a.png");
    expect(resolveRelative("docs/intro.md", "/assets/logo.svg")).toBe("assets/logo.svg");
    expect(resolveRelative("docs/intro.md", "my%20shot.png?raw=true#x")).toBe("docs/my shot.png");
  });

  it("keeps artifacts among the artifacts", () => {
    expect(resolveRelative("artifact:report/summary.md", "chart.png")).toBe("artifact:report/chart.png");
    expect(resolveRelative("artifact:summary.md", "../x.png")).toBeNull();
  });

  it("never climbs out of the root", () => {
    expect(resolveRelative("README.md", "../secret.png")).toBeNull();
    expect(resolveRelative("docs/a.md", "../../etc/passwd")).toBeNull();
    expect(resolveRelative("docs/a.md", "/../x.png")).toBeNull();
    expect(resolveRelative("docs/a.md", "x/../../../y.png")).toBeNull();
    expect(resolveRelative("docs/a.md", "%2e%2e/%2e%2e/y.png")).toBeNull();
  });

  it("leaves URLs and anchors alone", () => {
    for (const ref of ["https://example.com/a.png", "data:image/png;base64,AA", "javascript:alert(1)", "//cdn.dev/a.png", "#tour", ""]) {
      expect(resolveRelative("README.md", ref)).toBeNull();
    }
    expect(isExternalRef("mailto:a@b.c")).toBe(true);
    expect(isExternalRef("docs/a.md")).toBe(false);
  });
});
