// @vitest-environment jsdom
import { render, waitFor } from "@testing-library/react";
import type { DockviewApi } from "dockview-react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import type { LayoutProfileContribution, LayoutSpec } from "@/lib/protocol";
import { mountedDocks } from "@/features/workspace/dock-registry";
import { loadLayoutBefore, saveLayoutBefore } from "@/features/workspace/layout-storage";
import { findPanel, placePanel } from "@/features/workspace/placement";
import { applySidebarLayout, SIDEBAR_GROUP_ID } from "@/features/workspace/sidebar/sidebar-group";
import { Workspace } from "@/features/workspace/Workspace";
import manifest from "../../../src-tauri/resources/extensions/muon.layouts/muon-extension.json";
import { applyLayout, isUntouched, offerGroup, restoreLayout } from "./apply";
import { resolveLayout, type LayoutContext } from "./resolve";

// Panel contents are irrelevant here and would reach for Tauri.
vi.mock("@/features/workspace/panels/registry", () => ({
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

const PROFILES = manifest.contributes.layoutProfiles as unknown as Omit<LayoutProfileContribution, "extensionId" | "detectFiles">[];
const spec = (id: string) => PROFILES.find((p) => p.id === id)!.spec;

const context = (over: Partial<LayoutContext> = {}): LayoutContext => ({
  focused: "t1",
  others: ["t2"],
  known: () => true,
  extensionPanels: [],
  serverUrl: null,
  ...over,
});

let tabs = 0;
/** A project tab's dock with the activity bar's default layout, on thread t1. */
async function dock(): Promise<DockviewApi> {
  const tabId = `project:layouts${++tabs}`;
  render(<Workspace tab={{ id: tabId, kind: "project", projectId: `layouts${tabs}` }} shown />);
  await waitFor(() => expect(mountedDocks().has(tabId)).toBe(true));
  const api = mountedDocks().get(tabId)!;
  applySidebarLayout(api, { kind: "agent", agentId: "t1" });
  return api;
}

/** The dock's grid as panel kinds: a group is a list of kinds, a split a list of those. */
function shape(api: DockviewApi): unknown {
  const layout = api.toJSON();
  type GridNode = (typeof layout)["grid"]["root"];
  const walk = (node: GridNode): unknown =>
    Array.isArray(node.data) ? node.data.map(walk) : node.data.views.map((id) => (layout.panels[id].params as { kind: string }).kind);
  return walk(layout.grid.root);
}

const firstGroupId = (api: DockviewApi) => {
  const root = api.toJSON().grid.root;
  return Array.isArray(root.data) && !Array.isArray(root.data[0].data) ? root.data[0].data.id : null;
};

const apply = (api: DockviewApi, layout: LayoutSpec, over?: Partial<LayoutContext>) => applyLayout(api, resolveLayout(layout, context(over)), { activityBar: true });

describe("applyLayout", () => {
  const expected: Record<string, unknown> = {
    website: [["threads", "fileTree"], ["agent"], ["browser", "changes", "artifacts"]],
    game: [["threads", "fileTree"], [["agent"], ["terminal", "processes"]], ["artifacts", "changes"]],
    backend: [["threads", "fileTree", "search"], [["agent"], ["terminal", "processes"]], ["changes", "project"]],
    review: [["threads", "fileTree", "search"], ["agent"], ["changes"]],
    writing: [["threads", "fileTree", "search"], ["agent"], ["artifacts", "project"]],
    agents: [["threads", "fileTree"], [[["agent"], ["agent"]], ["processes", "changes"]]],
  };

  it("ships the profiles it's tested with", () => {
    expect(PROFILES.map((p) => p.id)).toEqual(Object.keys(expected));
  });

  for (const [id, groups] of Object.entries(expected)) {
    it(`lays out ${id} with Threads in the sidebar, at the left`, async () => {
      const api = await dock();
      apply(api, spec(id));
      expect(shape(api)).toEqual(groups);
      expect(firstGroupId(api)).toBe(SIDEBAR_GROUP_ID);
      // The thread in focus is in front, and its group carries offers from now on.
      const thread = findPanel(api, { kind: "agent", agentId: "t1" })!;
      expect(api.activePanel).toBe(thread);
      expect(offerGroup(api)).toBe(thread.group);
    });
  }

  it("skips kinds the dock doesn't have", async () => {
    const api = await dock();
    apply(api, spec("game"), { known: (kind) => kind !== "terminal" && kind !== "browser" });
    expect(shape(api)).toEqual([["threads", "fileTree"], [["agent"], ["processes"]], ["artifacts", "changes"]]);
    const other = await dock();
    apply(other, spec("website"), { known: (kind) => kind !== "browser" });
    expect(shape(other)).toEqual([["threads", "fileTree"], ["agent"], ["changes", "artifacts"]]);
  });

  it("keeps panels the layout doesn't mention, where they'd open by default", async () => {
    const api = await dock();
    placePanel(api, { kind: "diff", agentId: "t1", path: "src/a.ts" }, { keep: true });
    apply(api, spec("review"));
    expect(shape(api)).toEqual([["threads", "fileTree", "search"], ["agent", "diff"], ["changes"]]);
  });

  it("goes back to the layout it replaced", async () => {
    const api = await dock();
    placePanel(api, { kind: "changes" }, { keep: true });
    const before = shape(api);
    saveLayoutBefore("project:undo", api.toJSON());
    apply(api, spec("agents"));
    expect(shape(api)).not.toEqual(before);
    restoreLayout(api, loadLayoutBefore("project:undo")!, () => true);
    expect(shape(api)).toEqual(before);
  });

  it("tells a tab nobody arranged from one somebody did", async () => {
    const api = await dock();
    expect(isUntouched(api)).toBe(true);
    placePanel(api, { kind: "changes" });
    expect(isUntouched(api)).toBe(false);
  });
});
