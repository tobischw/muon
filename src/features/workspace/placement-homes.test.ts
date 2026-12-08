import { describe, expect, it } from "vitest";
import { PANEL_KINDS } from "./panels";
import { chooseGroup, HOMES, homeOf, majorityArea, takesOwnGroup, type Area, type GroupFacts } from "./placement-homes";

const kindsIn = (area: Area) =>
  Object.entries(HOMES)
    .filter(([, home]) => home === area)
    .map(([kind]) => kind)
    .sort();

describe("HOMES", () => {
  it("gives every kind but extension panels a home", () => {
    expect(Object.keys(HOMES).sort()).toEqual(PANEL_KINDS.filter((k) => k !== "extension").sort());
  });

  it("puts shells at the bottom, what threads are about in the center, and the activity bar's views in the sidebar", () => {
    expect(kindsIn("bottom")).toEqual(["process", "terminal"]);
    expect(kindsIn("center")).toEqual(["agent", "artifact", "browser", "diff", "file", "gitDiff", "newThread", "skill"]);
    expect(kindsIn("sidebar")).toEqual(["artifacts", "changes", "fileTree", "git", "people", "processes", "project", "search", "skills", "team", "threads"]);
  });

  it("gives web pages a group of their own beside the thread", () => {
    expect(PANEL_KINDS.filter(takesOwnGroup)).toEqual(["browser"]);
  });
});

describe("homeOf", () => {
  const board = { kind: "extension", extensionId: "acme.board", panelId: "board" } as const;

  it("reads the table for Muon's panels", () => {
    expect(homeOf({ kind: "terminal" })).toBe("bottom");
    expect(homeOf({ kind: "agent", agentId: "a" })).toBe("center");
  });

  it("puts an extension panel where its manifest asks, else in the center", () => {
    expect(homeOf(board)).toBe("center");
    for (const placement of ["sidebar", "bottom", "center"] as const) expect(homeOf(board, () => placement)).toBe(placement);
  });
});

describe("majorityArea", () => {
  it("is the most common home, the center on a tie or with nothing", () => {
    expect(majorityArea(["bottom", "bottom", "center"])).toBe("bottom");
    expect(majorityArea(["sidebar", "sidebar"])).toBe("sidebar");
    expect(majorityArea(["sidebar", "center"])).toBe("center");
    expect(majorityArea(["bottom", "sidebar"])).toBe("bottom");
    expect(majorityArea([])).toBe("center");
  });
});

describe("chooseGroup", () => {
  const g = (group: string, area: Area, facts: Partial<GroupFacts<string>> = {}): GroupFacts<string> => ({ group, area, active: false, holdsSame: false, ...facts });

  it("takes a group holding the same kind, the active one first, else the active group, else the first", () => {
    expect(chooseGroup([g("a", "center"), g("b", "center", { holdsSame: true }), g("c", "center", { holdsSame: true, active: true })], "center", false)).toBe("c");
    expect(chooseGroup([g("a", "center", { active: true }), g("b", "center", { holdsSame: true })], "center", false)).toBe("b");
    expect(chooseGroup([g("a", "center"), g("b", "center", { active: true })], "center", false)).toBe("b");
    expect(chooseGroup([g("a", "center"), g("b", "center")], "center", false)).toBe("a");
  });

  it("stays in the area, and none there means one has to be made", () => {
    expect(chooseGroup([g("side", "sidebar", { active: true, holdsSame: true }), g("main", "center")], "bottom", false)).toBeUndefined();
    expect(chooseGroup([g("side", "sidebar", { active: true }), g("main", "center")], "center", false)).toBe("main");
  });

  it("joins only a group of its kind for kinds with their own", () => {
    expect(chooseGroup([g("main", "center", { active: true })], "center", true)).toBeUndefined();
    expect(chooseGroup([g("main", "center", { active: true }), g("pages", "center", { holdsSame: true })], "center", true)).toBe("pages");
  });
});

