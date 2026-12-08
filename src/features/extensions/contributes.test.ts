import { describe, expect, it } from "vitest";
import { readText } from "@/sdk/styles/read-file";
import { CONTRIBUTION_KINDS, CONTRIBUTION_LABEL, contributesKind, contributesQuery } from "./contributes";

/** The manifest schema's contribution points; validate.rs checks the Rust manifest lists the same. */
const schema = JSON.parse(readText("../../../docs/schemas/muon-extension.schema.json", import.meta.url)) as {
  $defs: { contributes: { properties: Record<string, unknown> } };
};

describe("contributes filter", () => {
  it("lists external agents first, and every kind has a label", () => {
    expect(CONTRIBUTION_KINDS[0]).toBe("externalAgents");
    expect(CONTRIBUTION_KINDS).toHaveLength(13);
    for (const kind of CONTRIBUTION_KINDS) expect(CONTRIBUTION_LABEL[kind]).toBeTruthy();
  });

  it("offers only kinds the manifest schema has", () => {
    const points = Object.keys(schema.$defs.contributes.properties);
    for (const kind of CONTRIBUTION_KINDS) expect(points, kind).toContain(kind);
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
