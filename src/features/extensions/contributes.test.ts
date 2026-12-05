import { describe, expect, it } from "vitest";
import { CONTRIBUTION_KINDS, CONTRIBUTION_LABEL, contributesKind, contributesQuery } from "./contributes";

describe("contributes filter", () => {
  it("lists external agents first, and every kind has a label", () => {
    expect(CONTRIBUTION_KINDS[0]).toBe("externalAgents");
    expect(CONTRIBUTION_KINDS).toHaveLength(11);
    for (const kind of CONTRIBUTION_KINDS) expect(CONTRIBUTION_LABEL[kind]).toBeTruthy();
  });

  it("matches by kind, and lets everything through without one", () => {
    expect(contributesKind(["themes", "settings"], "themes")).toBe(true);
    expect(contributesKind(["themes"], "externalAgents")).toBe(false);
    expect(contributesKind([], null)).toBe(true);
  });

  it("turns the filter into the search query's kinds", () => {
    expect(contributesQuery(null)).toEqual([]);
    expect(contributesQuery("externalAgents")).toEqual(["externalAgents"]);
  });
});
