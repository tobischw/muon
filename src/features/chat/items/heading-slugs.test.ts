import { describe, expect, it } from "vitest";
import { anchorIds, createSlugger, rehypeHeadingIds } from "./heading-slugs";

describe("createSlugger", () => {
  it("slugs headings like GitHub", () => {
    const slug = createSlugger();
    expect(slug("Get started")).toBe("get-started");
    expect(slug("What's new in v2.0?")).toBe("whats-new-in-v20");
    expect(slug("snake_case & C++")).toBe("snake_case--c");
    expect(slug("Über Größe")).toBe("über-größe");
    expect(slug("  Spaced ")).toBe("--spaced-");
  });

  it("numbers repeats", () => {
    const slug = createSlugger();
    expect([slug("Usage"), slug("Usage"), slug("Usage-1"), slug("Usage")]).toEqual(["usage", "usage-1", "usage-1-1", "usage-2"]);
  });
});

describe("rehypeHeadingIds", () => {
  it("gives headings without an id their slug", () => {
    const heading = (text: string, id?: string) => ({
      type: "element",
      tagName: "h2",
      properties: id ? { id } : {},
      children: [{ type: "text", value: text }],
    });
    const tree = { type: "root", children: [heading("Tour"), heading("Tour"), heading("Mine", "user-content-mine")] };
    rehypeHeadingIds()(tree);
    expect(tree.children.map((h) => h.properties.id)).toEqual(["tour", "tour-1", "user-content-mine"]);
  });
});

describe("anchorIds", () => {
  it("tries the id, its sanitized form, and lowercase", () => {
    expect(anchorIds("#Tour")).toEqual(["Tour", "user-content-Tour", "tour", "user-content-tour"]);
    expect(anchorIds("#caf%C3%A9")).toEqual(["café", "user-content-café"]);
    expect(anchorIds("#")).toEqual([]);
  });
});
