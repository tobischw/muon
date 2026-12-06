import { describe, expect, it } from "vitest";
import { markdownFor, shotFor } from "./content";
import { titleOf } from "./markdown";
import { PAGES, pathOf } from "./routes";

describe("docs content", () => {
  it("has a titled page for every entry in the sidebar", () => {
    for (const page of PAGES) {
      const markdown = markdownFor(page.slug);
      expect(markdown, page.slug).toBeDefined();
      expect(titleOf(markdown!), page.slug).toBeTruthy();
    }
  });

  it("links only to docs pages that exist", () => {
    const paths = new Set(PAGES.map((page) => pathOf(page.slug)));
    for (const page of PAGES) {
      for (const [, href] of markdownFor(page.slug)!.matchAll(/\]\((\/docs[^)#\s]*)/g)) {
        expect(paths.has(href.replace(/\/$/, "")), `${page.slug} → ${href}`).toBe(true);
      }
    }
  });

  it("finds screenshots in both themes", () => {
    expect(shotFor("shot:interactive")?.light).toMatch(/interactive-light/);
    expect(shotFor("shot:nope")).toBeUndefined();
    expect(shotFor("https://example.com/a.png")).toBeUndefined();
    for (const page of PAGES) {
      for (const [, src] of markdownFor(page.slug)!.matchAll(/!\[[^\]]*\]\((shot:[^)\s]+)/g)) {
        expect(shotFor(src), `${page.slug}: ${src}`).toBeDefined();
      }
    }
  });
});
