// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";
import { EXTENSIONS_TAB_ID, projectOf, trackFocus, useTabs } from "./tabs-store";

const order = () => useTabs.getState().tabs.map((t) => t.id);

describe("pinned top tabs", () => {
  beforeEach(() => {
    useTabs.setState({ tabs: [], activeTabId: null });
    ["a", "b", "c"].forEach((id) => useTabs.getState().openProject(id));
  });

  it("move pinned tabs to the front and keep new tabs after them", () => {
    useTabs.getState().setPinned("project:c", true);
    expect(order()).toEqual(["project:c", "project:a", "project:b"]);
    useTabs.getState().openProject("d");
    expect(order()).toEqual(["project:c", "project:a", "project:b", "project:d"]);
  });

  it("keep moves within their section", () => {
    useTabs.getState().setPinned("project:c", true);
    useTabs.getState().move("project:b", 0);
    expect(order()).toEqual(["project:c", "project:b", "project:a"]);
    useTabs.getState().move("project:c", 2);
    expect(order()).toEqual(["project:c", "project:b", "project:a"]);
  });

  it("put an unpinned tab first among the unpinned", () => {
    useTabs.getState().setPinned("project:b", true);
    useTabs.getState().setPinned("project:c", true);
    useTabs.getState().setPinned("project:b", false);
    expect(order()).toEqual(["project:c", "project:b", "project:a"]);
  });
});

describe("the selected agent", () => {
  beforeEach(() => useTabs.setState({ tabs: [], activeTabId: null, activeAgent: {} }));

  it("is cleared when a new-thread panel takes focus", () => {
    const tabId = useTabs.getState().openProject("a");
    trackFocus(tabId, { kind: "agent", agentId: "t1" });
    expect(useTabs.getState().activeAgent[tabId]).toBe("t1");
    trackFocus(tabId, { kind: "newThread" });
    expect(useTabs.getState().activeAgent[tabId]).toBeUndefined();
  });
});

describe("the Extensions tab", () => {
  beforeEach(() => useTabs.setState({ tabs: [], activeTabId: null }));

  it("opens once, belongs to no project, and survives reconciling projects", () => {
    useTabs.getState().openProject("a");
    useTabs.getState().openExtensions();
    useTabs.getState().openExtensions();
    expect(order()).toEqual(["project:a", EXTENSIONS_TAB_ID]);
    expect(useTabs.getState().activeTabId).toBe(EXTENSIONS_TAB_ID);
    expect(projectOf(useTabs.getState().tabs[1])).toBeNull();

    useTabs.getState().reconcile([]);
    expect(order()).toEqual([EXTENSIONS_TAB_ID]);
  });
});
