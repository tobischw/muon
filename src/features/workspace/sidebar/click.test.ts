import { describe, expect, it } from "vitest";
import { panelKey, type PanelSpec } from "../panels";
import { clickAction, inSidebar, isShown, openElsewhere, type SidebarState } from "./click";

const panel = (spec: PanelSpec, inSidebar: boolean) => ({ key: panelKey(spec), spec, title: "Panel", inSidebar });

const panels = [panel({ kind: "threads" }, true), panel({ kind: "agent", agentId: "t-1" }, true), panel({ kind: "search" }, false)];
const open: SidebarState = { panels, front: "threads", collapsed: false };
const collapsed: SidebarState = { ...open, collapsed: true };

describe("where a panel is", () => {
  it("tells the sidebar's panels from those dragged elsewhere and those not open", () => {
    expect(inSidebar(open, "agent:t-1")).toBe(true);
    expect(openElsewhere(open, "search:active")).toBe(true);
    expect(inSidebar(open, "sourceControl:active")).toBe(false);
    expect(openElsewhere(open, "sourceControl:active")).toBe(false);
  });
});

describe("clickAction", () => {
  it("collapses the sidebar when its shown panel is clicked", () => {
    expect(isShown(open, "threads")).toBe(true);
    expect(clickAction(open, "threads")).toBe("collapse");
  });

  it("shows a panel behind the front one, of any kind, or a view that isn't open", () => {
    expect(clickAction(open, "agent:t-1")).toBe("show");
    expect(clickAction(open, "sourceControl:active")).toBe("show");
  });

  it("expands a collapsed sidebar, even on the panel it was showing", () => {
    expect(isShown(collapsed, "threads")).toBe(false);
    expect(clickAction(collapsed, "threads")).toBe("show");
  });

  it("shows a view in a new sidebar when there is none", () => {
    expect(clickAction({ panels: [], front: null, collapsed: true }, "threads")).toBe("show");
  });
});
