import { describe, expect, it } from "vitest";
import { clickAction, isShown, sidebarState } from "./click";

describe("sidebarState", () => {
  it("places each view: in the sidebar, elsewhere, or closed when absent", () => {
    const state = sidebarState(
      [
        { key: "threads", inSidebar: true },
        { key: "search:active", inSidebar: false },
      ],
      "threads",
      true,
    );
    expect(state).toEqual({ places: { threads: "sidebar", "search:active": "elsewhere" }, front: "threads", collapsed: false });
  });

  it("counts a view open twice where the sidebar has it", () => {
    const panels = [
      { key: "threads", inSidebar: false },
      { key: "threads", inSidebar: true },
      { key: "threads", inSidebar: false },
    ];
    expect(sidebarState(panels, null, true).places.threads).toBe("sidebar");
  });
});

describe("clickAction", () => {
  const panels = [
    { key: "threads", inSidebar: true },
    { key: "fileTree:active", inSidebar: true },
    { key: "search:active", inSidebar: false },
  ];
  const open = sidebarState(panels, "threads", true);
  const collapsed = sidebarState(panels, "threads", false);

  it("collapses the sidebar when its shown view is clicked", () => {
    expect(clickAction(open, "threads")).toBe("collapse");
  });

  it("shows a view behind the front one, or one that isn't open", () => {
    expect(clickAction(open, "fileTree:active")).toBe("show");
    expect(clickAction(open, "changes:active")).toBe("show");
  });

  it("expands a collapsed sidebar, even on the view it was showing", () => {
    expect(isShown(collapsed, "threads")).toBe(false);
    expect(clickAction(collapsed, "threads")).toBe("show");
    expect(clickAction(collapsed, "fileTree:active")).toBe("show");
  });

  it("focuses a view dragged out of the sidebar where it is now", () => {
    expect(clickAction(open, "search:active")).toBe("focus");
    expect(clickAction(collapsed, "search:active")).toBe("focus");
  });

  it("shows a view in a new sidebar when there is none", () => {
    expect(clickAction(sidebarState([], null, false), "threads")).toBe("show");
  });
});
