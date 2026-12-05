import { describe, expect, it } from "vitest";
import { arrangeMenu, type MenuItem } from "./menu";

const item = (label: string, extra: Partial<MenuItem> = {}): MenuItem => ({ label, onSelect: () => {}, ...extra });
const labels = (groups: MenuItem[][]) => groups.map((group) => group.map((i) => i.label));

describe("arrangeMenu", () => {
  it("skips falsy entries and empty groups", () => {
    expect(labels(arrangeMenu([[item("Open"), false], [null, undefined], [item("Copy")]]))).toEqual([["Open"], ["Copy"]]);
  });

  it("moves destructive items into a last group of their own", () => {
    const groups = arrangeMenu([[item("Stop", { destructive: true }), item("Open")], [item("Copy")]]);
    expect(labels(groups)).toEqual([["Open"], ["Copy"], ["Stop"]]);
  });

  it("puts lead items first", () => {
    expect(labels(arrangeMenu([[item("Copy text")]], [item("Copy")]))).toEqual([["Copy"], ["Copy text"]]);
  });
});
