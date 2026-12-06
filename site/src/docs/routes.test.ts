import { describe, expect, it } from "vitest";
import { DOCS } from "./nav";
import { neighbors, PAGES, pageFor, pathOf, slugOf } from "./routes";

describe("docs routes", () => {
  it("maps paths to slugs and back", () => {
    expect(slugOf("/docs")).toBe("");
    expect(slugOf("/docs/")).toBe("");
    expect(slugOf("/docs/multiplayer/relays")).toBe("multiplayer/relays");
    expect(slugOf("/docsx")).toBeNull();
    expect(slugOf("/")).toBeNull();
    expect(pathOf("")).toBe("/docs");
    expect(pathOf("multiplayer/relays")).toBe("/docs/multiplayer/relays");
  });

  it("has unique slugs and a page for the deep link the docs promise", () => {
    const slugs = PAGES.map((page) => page.slug);
    expect(new Set(slugs).size).toBe(slugs.length);
    expect(pageFor("multiplayer/relays")?.title).toBe("Running a relay");
    expect(DOCS.every((group) => group.pages.length > 0)).toBe(true);
  });

  it("links pages in reading order across groups", () => {
    expect(neighbors("").previous).toBeUndefined();
    const lastOfFirst = DOCS[0].pages.at(-1)!.slug;
    expect(neighbors(lastOfFirst).next?.slug).toBe(DOCS[1].pages[0].slug);
    expect(neighbors(PAGES.at(-1)!.slug).next).toBeUndefined();
    expect(neighbors("nope")).toEqual({});
  });
});
