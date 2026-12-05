import { describe, expect, it } from "vitest";
import { pinnedFirst } from "./pinned-tabs";

const tab = (id: string, pinned = false) => ({ id, pinned });
const ids = (tabs: { id: string }[]) => tabs.map((t) => t.id);

describe("pinnedFirst", () => {
  it("moves pinned tabs ahead, keeping each part's order", () => {
    const order = pinnedFirst([tab("a"), tab("p1", true), tab("b"), tab("p2", true)], (t) => t.pinned);
    expect(ids(order)).toEqual(["p1", "p2", "a", "b"]);
  });

  it("puts a newly pinned tab last among the pinned, and an unpinned one first among the rest", () => {
    const isPinned = (t: { pinned: boolean }) => t.pinned;
    expect(ids(pinnedFirst([tab("p1", true), tab("a"), tab("b", true)], isPinned))).toEqual(["p1", "b", "a"]);
    expect(ids(pinnedFirst([tab("p1"), tab("p2", true), tab("a")], isPinned))).toEqual(["p2", "p1", "a"]);
  });

  it("leaves an already ordered strip as is", () => {
    const strip = [tab("p", true), tab("a"), tab("b")];
    expect(pinnedFirst(strip, (t) => t.pinned)).toEqual(strip);
  });
});
