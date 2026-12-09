import { beforeEach, describe, expect, it } from "vitest";
import type { AddGroupOptions, AddPanelOptions, DockviewApi, DockviewGroupPanel, IDockviewPanel } from "dockview-react";
import { BOTTOM_GROUP_ID, SIDEBAR_GROUP_ID } from "./dock-groups";
import { rememberPlace, resetPanelPlaces } from "./panel-places";
import type { PanelParams, PanelSpec } from "./panels";
import { findPanel, groupArea, isMainKind, paramsOf, placePanel, placePanelInGroup } from "./placement";

beforeEach(() => resetPanelPlaces());

interface FakePanel {
  id: string;
  params: unknown;
  title: string;
  group: FakeGroup;
  api: {
    updateParameters: (params: unknown) => void;
    setActive: () => void;
    setTitle: (title: string) => void;
    moveTo: (options: { group: FakeGroup }) => void;
    isMaximized: () => boolean;
  };
}

interface FakeGroup {
  id: string;
  panels: FakePanel[];
  api: { setSize: (size: { width?: number; height?: number }) => void };
  size?: { width?: number; height?: number };
}

/** Just enough of dockview: groups of panels, the active panel, maximizing, and every add call. */
function fakeDock() {
  const groups: FakeGroup[] = [];
  const added: AddPanelOptions[] = [];
  const groupsAdded: AddGroupOptions[] = [];
  let active: FakePanel | null = null;
  let maximized: FakeGroup | null = null;

  const newGroup = (id = `g${groups.length}`) => {
    const group: FakeGroup = { id, panels: [], api: { setSize: (size) => (group.size = size) } };
    groups.push(group);
    return group;
  };

  const panel = (id: string, params: unknown, title: string, group: FakeGroup): FakePanel => {
    const p: FakePanel = {
      id,
      params,
      title,
      group,
      api: {
        updateParameters: (next) => (p.params = next),
        setActive: () => (active = p),
        setTitle: (t) => (p.title = t),
        moveTo: ({ group: to }) => {
          p.group.panels = p.group.panels.filter((x) => x !== p);
          to.panels.push(p);
          p.group = to;
        },
        isMaximized: () => maximized === p.group,
      },
    };
    group.panels.push(p);
    return p;
  };

  const api = {
    get panels() {
      return groups.flatMap((g) => g.panels);
    },
    get groups() {
      return groups.filter((g) => g.panels.length > 0);
    },
    get activeGroup() {
      return active?.group;
    },
    height: 1000,
    hasMaximizedGroup: () => maximized !== null,
    exitMaximizedGroup: () => (maximized = null),
    addGroup(options: AddGroupOptions) {
      groupsAdded.push(options);
      return newGroup(options.id);
    },
    addPanel(options: AddPanelOptions) {
      added.push(options);
      const position = options.position as { referenceGroup?: FakeGroup; direction?: string } | undefined;
      const group = position?.referenceGroup && position.direction === "within" ? position.referenceGroup : newGroup();
      const p = panel(options.id, options.params, options.title ?? "", group);
      active = p;
      return p;
    },
  };

  /** Seeds a panel showing `params` in a group of its own, or in `group`. */
  const seed = (params: PanelParams | Record<string, unknown>, group = newGroup()) => panel(`seed:${api.panels.length}`, params, "seed", group);

  return {
    api: api as unknown as DockviewApi,
    added,
    groupsAdded,
    seed,
    newGroup,
    active: () => active,
    maximize: (group: FakeGroup) => (maximized = group),
    maximized: () => maximized,
    paramsIn: (group: FakeGroup) => group.panels.map((p) => p.params as PanelParams),
  };
}

const asPanel = (p: FakePanel) => p as unknown as IDockviewPanel;
const asGroup = (g: FakeGroup) => g as unknown as DockviewGroupPanel;
const file = (path: string): PanelSpec => ({ kind: "file", agentId: "t", path });

/** The default layout with the activity bar: the sidebar on Threads, then the thread, in front. */
function sidebarAndThread() {
  const dock = fakeDock();
  const sidebar = dock.seed({ kind: "threads" }, dock.newGroup(SIDEBAR_GROUP_ID)).group;
  const thread = dock.seed({ kind: "agent", agentId: "a", preview: false });
  thread.api.setActive();
  return { dock, sidebar, main: thread.group };
}

describe("isMainKind and paramsOf", () => {
  it("tells main content from the views around it", () => {
    expect(["agent", "newThread", "file", "diff", "artifact", "browser"].every((k) => isMainKind(k as PanelParams["kind"]))).toBe(true);
    expect(
      ["threads", "fileTree", "project", "changes", "search", "artifacts", "processes", "terminal", "process", "extension"].some((k) =>
        isMainKind(k as PanelParams["kind"]),
      ),
    ).toBe(false);
  });

  it("reads only panel params it knows", () => {
    const dock = fakeDock();
    expect(paramsOf(asPanel(dock.seed({ kind: "threads" })))).toEqual({ kind: "threads" });
    expect(paramsOf(asPanel(dock.seed({ kind: "welcome" })))).toBeNull();
  });
});

describe("placePanel", () => {
  it("focuses the panel already showing the same thing instead of adding one", () => {
    const dock = fakeDock();
    const existing = dock.seed({ kind: "agent", agentId: "a", preview: true });
    dock.seed({ kind: "threads" });

    expect(placePanel(dock.api, { kind: "agent", agentId: "a" })).toBe(existing);
    expect(dock.added).toEqual([]);
    expect(dock.active()).toBe(existing);
    // Opened again without `keep`, a preview stays a preview.
    expect(existing.params).toEqual({ kind: "agent", agentId: "a", preview: true });
  });

  it("focuses an open panel where it is, even outside its home", () => {
    const { dock, main } = sidebarAndThread();
    const shell = dock.seed({ kind: "terminal", processId: "p", preview: false }, main);
    expect(placePanel(dock.api, { kind: "terminal", processId: "p" })).toBe(shell);
    expect(shell.group).toBe(main);
    expect(dock.groupsAdded).toEqual([]);
  });

  it("keeps a focused preview when asked, and never turns a kept panel back into a preview", () => {
    const dock = fakeDock();
    const existing = dock.seed({ ...file("a.ts"), preview: true });
    placePanel(dock.api, file("a.ts"), { keep: true });
    expect(existing.params).toMatchObject({ preview: false });
    placePanel(dock.api, file("a.ts"));
    expect(existing.params).toMatchObject({ preview: false });
  });

  it("carries the new spec's extras onto the focused panel, like the line to show", () => {
    const dock = fakeDock();
    const existing = dock.seed({ ...file("a.ts"), preview: false });
    placePanel(dock.api, { ...file("a.ts"), target: { line: 12 } } as PanelSpec);
    expect(existing.params).toMatchObject({ target: { line: 12 } });
  });

  it("reuses the preview of the same kind for something else", () => {
    const dock = fakeDock();
    const preview = dock.seed({ ...file("a.ts"), preview: true });
    const placed = placePanel(dock.api, file("b.ts"));
    expect(placed).toBe(preview);
    expect(preview.params).toEqual({ ...file("b.ts"), preview: true });
    expect(preview.title).toBe("b.ts");
    expect(dock.added).toEqual([]);
  });

  it("adds a new panel instead of reusing the preview when kept, positioned or beside", () => {
    for (const options of [{ keep: true }, { beside: true }, { position: { direction: "below" as const } }]) {
      const dock = fakeDock();
      const preview = dock.seed({ ...file("a.ts"), preview: true });
      placePanel(dock.api, file("b.ts"), options);
      expect(preview.params).toMatchObject({ path: "a.ts" });
      expect(dock.added).toHaveLength(1);
    }
  });

  it("doesn't reuse kept panels or previews of another kind", () => {
    const dock = fakeDock();
    dock.seed({ ...file("a.ts"), preview: false });
    dock.seed({ kind: "agent", agentId: "x", preview: true });
    placePanel(dock.api, file("b.ts"));
    expect(dock.added).toHaveLength(1);
    expect(dock.added[0]).toMatchObject({ component: "file", title: "b.ts", params: { ...file("b.ts"), preview: true } });
    expect(dock.added[0].id).toMatch(/^file:/);
  });

  it("adds kinds without previews kept, and takes the title it's given", () => {
    const dock = fakeDock();
    placePanel(dock.api, { kind: "threads" });
    placePanel(dock.api, { kind: "agent", agentId: "a" }, { title: "Fix the build" });
    expect(dock.added.map((a) => [a.params, a.title])).toEqual([
      [{ kind: "threads", preview: false }, "Threads"],
      [{ kind: "agent", agentId: "a", preview: true }, "Fix the build"],
    ]);
  });

  describe("home areas", () => {
    it("lets the dock decide in an empty dock", () => {
      const dock = fakeDock();
      placePanel(dock.api, { kind: "terminal" });
      expect(dock.added[0].position).toBeUndefined();
      expect(dock.groupsAdded).toEqual([]);
    });

    it("tells the sidebar and the bottom strip by id, other groups by what most of their panels are", () => {
      const { dock, sidebar, main } = sidebarAndThread();
      const bottom = dock.seed({ kind: "agent", agentId: "b", preview: false }, dock.newGroup(BOTTOM_GROUP_ID)).group;
      const shells = dock.seed({ kind: "terminal", processId: "p" }).group;
      dock.seed({ kind: "process", processId: "q", preview: false }, shells);
      dock.seed({ ...file("a.ts"), preview: false }, shells);
      const views = dock.seed({ kind: "sourceControl" }).group;
      expect([sidebar, main, bottom, shells, views].map((g) => groupArea(asGroup(g)))).toEqual(["sidebar", "center", "bottom", "bottom", "sidebar"]);
    });

    it("adds a terminal to the bottom group as a tab", () => {
      const { dock } = sidebarAndThread();
      const bottom = dock.seed({ kind: "terminal", processId: "p" }, dock.newGroup(BOTTOM_GROUP_ID)).group;
      placePanel(dock.api, { kind: "terminal" }, { keep: true });
      expect(dock.added[0].position).toEqual({ referenceGroup: bottom, direction: "within" });
    });

    it("makes a bottom strip under the main content, at 30% of the height, when there is none", () => {
      const { dock, main } = sidebarAndThread();
      placePanel(dock.api, { kind: "terminal" }, { keep: true });
      expect(dock.groupsAdded).toEqual([{ id: BOTTOM_GROUP_ID, referenceGroup: main, direction: "below" }]);
      const bottom = dock.active()!.group;
      expect(bottom.id).toBe(BOTTOM_GROUP_ID);
      expect(bottom.size).toEqual({ height: 300 });
      // Process output joins it.
      placePanel(dock.api, { kind: "process", processId: "p" });
      expect(dock.added[1].position).toEqual({ referenceGroup: bottom, direction: "within" });
    });

    it("puts main content in the main group, never the sidebar", () => {
      const { dock, sidebar, main } = sidebarAndThread();
      sidebar.panels[0].api.setActive();
      placePanel(dock.api, file("a.ts"));
      expect(dock.added[0].position).toEqual({ referenceGroup: main, direction: "within" });
    });

    it("makes a center group beside the sidebar, or above the bottom strip, when there is none", () => {
      const dock = fakeDock();
      const sidebar = dock.seed({ kind: "threads" }, dock.newGroup(SIDEBAR_GROUP_ID)).group;
      placePanel(dock.api, file("a.ts"));
      expect(dock.added[0].position).toEqual({ referenceGroup: sidebar, direction: "right" });

      const other = fakeDock();
      const bottom = other.seed({ kind: "terminal", processId: "p" }, other.newGroup(BOTTOM_GROUP_ID)).group;
      placePanel(other.api, file("a.ts"));
      expect(other.added[0].position).toEqual({ referenceGroup: bottom, direction: "above" });
    });

    it("joins a group already holding the same kind before the active one", () => {
      const { dock, main } = sidebarAndThread();
      const files = dock.seed({ ...file("a.ts"), preview: false }).group;
      placePanel(dock.api, file("b.ts"), { keep: true });
      placePanel(dock.api, { kind: "agent", agentId: "b" }, { keep: true });
      expect(dock.added.map((a) => a.position)).toEqual([
        { referenceGroup: files, direction: "within" },
        { referenceGroup: main, direction: "within" },
      ]);
    });

    it("puts side views in the sidebar, or splits them off to the left without one", () => {
      const { dock, sidebar } = sidebarAndThread();
      placePanel(dock.api, { kind: "sourceControl" });
      expect(dock.added[0].position).toEqual({ referenceGroup: sidebar, direction: "within" });

      const other = fakeDock();
      other.seed({ kind: "agent", agentId: "a", preview: false });
      placePanel(other.api, { kind: "search" });
      expect(other.added[0].position).toEqual({ direction: "left" });
    });

    it("opens a web page beside the thread, then with the other pages", () => {
      const { dock, main } = sidebarAndThread();
      placePanel(dock.api, { kind: "browser", url: "http://a" });
      expect(dock.added[0].position).toEqual({ referenceGroup: main, direction: "right" });
      const pages = dock.active()!.group;
      main.panels[0].api.setActive();
      placePanel(dock.api, { kind: "browser", url: "http://b" });
      expect(dock.added[1].position).toEqual({ referenceGroup: pages, direction: "within" });
    });

    it("reuses a preview only within the area it opens in", () => {
      const { dock, main } = sidebarAndThread();
      // A process preview dragged into the main content is left there.
      const moved = dock.seed({ kind: "process", processId: "p", preview: true }, main);
      const placed = placePanel(dock.api, { kind: "process", processId: "q" });
      expect(placed).not.toBe(moved);
      expect(moved.params).toMatchObject({ processId: "p" });
      // The one in the bottom strip is the preview from now on.
      expect(placePanel(dock.api, { kind: "process", processId: "r" })).toBe(placed);
      expect(dock.added).toHaveLength(1);
    });

    it("opens a kind where the user last dragged one, until the places are reset", () => {
      const { dock, main } = sidebarAndThread();
      rememberPlace({ kind: "terminal" }, "center", "bottom");
      placePanel(dock.api, { kind: "terminal", processId: "p" }, { keep: true });
      expect(dock.added[0].position).toEqual({ referenceGroup: main, direction: "within" });

      resetPanelPlaces();
      placePanel(dock.api, { kind: "terminal", processId: "q" }, { keep: true });
      expect(dock.active()!.group.id).toBe(BOTTOM_GROUP_ID);
    });

    it("ends focus mode to show a panel outside the focused group, not one inside it", () => {
      const { dock, main } = sidebarAndThread();
      dock.maximize(main);
      placePanel(dock.api, file("a.ts"));
      expect(dock.maximized()).toBe(main);
      placePanel(dock.api, { kind: "terminal" }, { keep: true });
      expect(dock.maximized()).toBeNull();
    });
  });

  it("opens beside the group it would join, else beside the active group", () => {
    const dock = fakeDock();
    const main = dock.seed({ kind: "agent", agentId: "a", preview: false });
    placePanel(dock.api, file("a.ts"), { beside: true });
    expect(dock.added[0].position).toEqual({ referenceGroup: main.group, direction: "right" });

    // No side view is open, so the changes split off beside the file just added, which is active.
    const fileGroup = dock.active()!.group;
    expect(fileGroup).not.toBe(main.group);
    placePanel(dock.api, { kind: "sourceControl" }, { beside: true });
    expect(dock.added[1].position).toEqual({ referenceGroup: fileGroup, direction: "right" });

    const empty = fakeDock();
    placePanel(empty.api, { kind: "sourceControl" }, { beside: true });
    expect(empty.added[0].position).toBeUndefined();
  });

  it("uses an explicit position as given", () => {
    const dock = fakeDock();
    const nav = dock.seed({ kind: "threads" });
    const position = { referenceGroup: asGroup(nav.group), direction: "within" as const };
    placePanel(dock.api, { kind: "agent", agentId: "a" }, { position });
    expect(dock.added[0]).toMatchObject({ position, params: { preview: true } });
  });
});

describe("placePanelInGroup", () => {
  it("moves the panel showing it into the group", () => {
    const dock = fakeDock();
    const existing = dock.seed({ kind: "sourceControl" });
    const target = dock.seed({ kind: "threads" }).group;
    placePanelInGroup(dock.api, { kind: "sourceControl" }, asGroup(target));
    expect(existing.group).toBe(target);
    expect(dock.added).toEqual([]);
    expect(dock.active()).toBe(existing);
  });

  it("adds it to the group when it isn't open", () => {
    const dock = fakeDock();
    const target = dock.seed({ kind: "threads" }).group;
    placePanelInGroup(dock.api, file("a.ts"), asGroup(target));
    expect(dock.paramsIn(target).map((p) => p.kind)).toEqual(["threads", "file"]);
  });
});

describe("findPanel", () => {
  it("matches by what a panel shows, skipping panels it can't read", () => {
    const dock = fakeDock();
    dock.seed({ kind: "welcome", agentId: "a" });
    const match = dock.seed({ kind: "agent", agentId: "a", preview: false });
    expect(findPanel(dock.api, { kind: "agent", agentId: "a" })).toBe(match);
    expect(findPanel(dock.api, { kind: "agent", agentId: "b" })).toBeUndefined();
    // A diff of the same file is a different panel.
    expect(findPanel(dock.api, { kind: "diff", agentId: "t", path: "a.ts" })).toBeUndefined();
  });
});
