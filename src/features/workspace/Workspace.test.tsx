// @vitest-environment jsdom
import { StrictMode } from "react";
import { render, waitFor } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { mountedDocks } from "./dock-registry";
import { panelKey, type PanelSpec } from "./panels";
import { paramsOf, placePanel } from "./placement";
import { readSidebar, showView, sidebarGroup } from "./sidebar/sidebar-group";
import { barItems, defaultViews } from "./sidebar/views";
import { Workspace } from "./Workspace";

// The stylesheet as written: jsdom applies no CSS, so what it hides is checked in its text.
const dockTheme = Object.values(import.meta.glob<string>("./dock-theme.css", { eager: true, query: "?raw", import: "default" }))[0];

// Panel contents are irrelevant here and would reach for Tauri.
vi.mock("./panels/registry", () => ({
  PANEL_COMPONENTS: new Proxy({}, { get: () => () => null }),
}));

beforeAll(() => {
  // jsdom has no layout engine.
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
});

describe("Workspace", () => {
  it("keeps its dock registered through StrictMode's remount", async () => {
    // dockview calls onReady once and survives the simulated unmount; the dock must
    // still be registered afterwards, or every "open" request waits forever.
    render(
      <StrictMode>
        <Workspace tab={{ id: "project:p1", kind: "project", projectId: "p1" }} shown />
      </StrictMode>,
    );
    await waitFor(() => expect(mountedDocks().has("project:p1")).toBe(true));
  });

  it("keeps pinned tabs at the start of their group", async () => {
    render(<Workspace tab={{ id: "project:p2", kind: "project", projectId: "p2" }} shown />);
    await waitFor(() => expect(mountedDocks().has("project:p2")).toBe(true));
    const api = mountedDocks().get("project:p2")!;
    // Kept, so the second doesn't replace the first as a preview would.
    const a = placePanel(api, { kind: "diff", agentId: "t", path: "a" }, { keep: true });
    const b = placePanel(api, { kind: "diff", agentId: "t", path: "b" }, { keep: true });
    const group = b.group;
    const strip = () => group.panels.map((p) => p.id);

    b.api.updateParameters({ ...paramsOf(b)!, pinned: true });
    await waitFor(() => expect(strip()[0]).toBe(b.id));

    // A tab dropped ahead of a pinned one goes back behind it.
    a.api.moveTo({ index: 0 });
    await waitFor(() => expect(strip().slice(0, 2)).toEqual([b.id, a.id]));
  });

  it("gives a panel moved into the sidebar its icon on the activity bar, and takes it away again", async () => {
    render(<Workspace tab={{ id: "project:p3", kind: "project", projectId: "p3" }} shown />);
    await waitFor(() => expect(mountedDocks().has("project:p3")).toBe(true));
    const api = mountedDocks().get("project:p3")!;
    const icons = () => barItems(defaultViews([]), readSidebar(api).panels).map((item) => item.key);
    const diff: PanelSpec = { kind: "diff", agentId: "t", path: "a" };

    const panel = placePanel(api, diff, { keep: true });
    expect(panel.group).not.toBe(sidebarGroup(api));
    expect(icons()).not.toContain(panelKey(diff));

    // A tab dragged into the sidebar group, as dockview moves it.
    panel.api.moveTo({ group: sidebarGroup(api)! });
    expect(icons()).toContain(panelKey(diff));

    // Dragged back out: no icon. Dropped on the bar: in the sidebar again, in front.
    panel.api.moveTo({ group: api.groups.find((g) => g !== sidebarGroup(api))! });
    expect(icons()).not.toContain(panelKey(diff));
    showView(api, diff);
    expect(panel.group).toBe(sidebarGroup(api));
    expect(readSidebar(api).front).toBe(panelKey(diff));
  });

  it("keeps the panels menu on the sidebar's header", async () => {
    const { container } = render(<Workspace tab={{ id: "project:p4", kind: "project", projectId: "p4" }} shown />);
    await waitFor(() => expect(mountedDocks().has("project:p4")).toBe(true));
    const api = mountedDocks().get("project:p4")!;
    const sidebar = sidebarGroup(api)!;
    await waitFor(() => expect(sidebar.element.querySelector('[aria-label="Show panel"]')).not.toBeNull());
    expect(container.querySelectorAll('[aria-label="Show panel"]')).toHaveLength(api.groups.length);
    // The sidebar's quieter strip must not hide the header's buttons.
    expect(dockTheme).toContain(".muon-sidebar");
    expect(dockTheme).not.toMatch(/muon-sidebar[^{]*actions-container/);
  });
});
