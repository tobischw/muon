import { describe, expect, it } from "vitest";
import { keepTabs, NO_KEPT_TABS, type KeptTabs } from "./kept-tabs";

const docks = new Set(["a", "b", "c", "d", "e"]);
const visit = (ids: (string | null)[], open = docks, limit = 3): KeptTabs => ids.reduce((kept, id) => keepTabs(kept, id, open, limit), NO_KEPT_TABS);

describe("keepTabs", () => {
  it("keeps the most recently shown docks, up to the limit", () => {
    expect(visit(["a", "b", "c", "d"]).recent).toEqual(["d", "c", "b"]);
    expect(visit(["a", "b", "a", "c", "d"]).recent).toEqual(["d", "c", "a"]);
  });

  it("never reorders docks that stay mounted", () => {
    const kept = visit(["a", "b", "c", "a", "b"]);
    expect(kept.mounted).toEqual(["a", "b", "c"]);
    // Showing a fourth unmounts the least recent (c) and adds the new one at the end.
    expect(keepTabs(kept, "d", docks, 3).mounted).toEqual(["a", "b", "d"]);
  });

  it("keeps the docks while a page without one shows", () => {
    expect(visit(["a", "b", "settings"]).mounted).toEqual(["a", "b"]);
    expect(visit(["a", null]).mounted).toEqual(["a"]);
  });

  it("drops closed tabs", () => {
    const kept = visit(["a", "b", "c"]);
    expect(keepTabs(kept, "c", new Set(["a", "c"]), 3)).toEqual({ mounted: ["a", "c"], recent: ["c", "a"] });
  });

  it("returns the same value when nothing changed", () => {
    const kept = visit(["a", "b"]);
    expect(keepTabs(kept, "b", docks, 3)).toBe(kept);
  });
});
