import { describe, expect, it } from "vitest";
import type { AddPanelOptions, DockviewApi, DockviewGroupPanel, IDockviewPanel } from "dockview-react";
import type { PanelParams, PanelSpec } from "./panels";
import { findPanel, isMainKind, paramsOf, placePanel, placePanelInGroup } from "./placement";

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
  };
}

interface FakeGroup {
  id: string;
  panels: FakePanel[];
}

/** Just enough of dockview: groups of panels, the active panel, and every addPanel call. */
function fakeDock() {
  const groups: FakeGroup[] = [];
  const added: AddPanelOptions[] = [];
  let active: FakePanel | null = null;

  const newGroup = () => {
    const group: FakeGroup = { id: `g${groups.length}`, panels: [] };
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
    seed,
    active: () => active,
    paramsIn: (group: FakeGroup) => group.panels.map((p) => p.params as PanelParams),
  };
}

const asPanel = (p: FakePanel) => p as unknown as IDockviewPanel;
const asGroup = (g: FakeGroup) => g as unknown as DockviewGroupPanel;
const file = (path: string): PanelSpec => ({ kind: "file", agentId: "t", path });

describe("isMainKind and paramsOf", () => {
  it("tells main content from the views around it", () => {
    expect(["agent", "newThread", "file", "diff", "artifact", "process"].every((k) => isMainKind(k as PanelParams["kind"]))).toBe(true);
    expect(["threads", "fileTree", "project", "changes", "search", "artifacts", "processes"].some((k) => isMainKind(k as PanelParams["kind"]))).toBe(false);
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

  describe("default position", () => {
    it("lets the dock decide in an empty dock", () => {
      const dock = fakeDock();
      placePanel(dock.api, { kind: "threads" });
      expect(dock.added[0].position).toBeUndefined();
    });

    it("joins the group already holding the panel's family", () => {
      const dock = fakeDock();
      const main = dock.seed({ kind: "agent", agentId: "a", preview: false });
      const side = dock.seed({ kind: "changes" });
      const nav = dock.seed({ kind: "threads" });
      placePanel(dock.api, file("a.ts"), { keep: true });
      placePanel(dock.api, { kind: "search" });
      placePanel(dock.api, { kind: "fileTree" });
      expect(dock.added.map((a) => a.position)).toEqual([
        { referenceGroup: main.group, direction: "within" },
        { referenceGroup: side.group, direction: "within" },
        { referenceGroup: nav.group, direction: "within" },
      ]);
    });

    it("splits navigation off to the left and the rest to the right", () => {
      const dock = fakeDock();
      dock.seed({ kind: "agent", agentId: "a", preview: false });
      placePanel(dock.api, { kind: "threads" });
      expect(dock.added[0].position).toEqual({ direction: "left" });

      const other = fakeDock();
      other.seed({ kind: "threads" });
      placePanel(other.api, { kind: "project" });
      placePanel(other.api, { kind: "diff", agentId: "t", path: "a.ts" });
      expect(other.added.map((a) => a.position)).toEqual([{ direction: "right" }, { direction: "right" }]);
    });

    it("puts artifacts and processes below the side views, or with each other", () => {
      const dock = fakeDock();
      const project = dock.seed({ kind: "changes" });
      placePanel(dock.api, { kind: "artifacts" });
      expect(dock.added[0].position).toEqual({ referenceGroup: project.group, direction: "below" });
      const shelf = dock.active()!.group;
      placePanel(dock.api, { kind: "processes" });
      expect(dock.added[1].position).toEqual({ referenceGroup: shelf, direction: "within" });
    });

    it("splits the shelf to the right without side views", () => {
      const dock = fakeDock();
      dock.seed({ kind: "agent", agentId: "a", preview: false });
      placePanel(dock.api, { kind: "artifacts" });
      expect(dock.added[0].position).toEqual({ direction: "right" });
    });
  });

  it("opens beside its family's group, else beside the active group", () => {
    const dock = fakeDock();
    const main = dock.seed({ kind: "agent", agentId: "a", preview: false });
    placePanel(dock.api, file("a.ts"), { beside: true });
    expect(dock.added[0].position).toEqual({ referenceGroup: main.group, direction: "right" });

    // No side view is open, so the changes split off beside the file just added, which is active.
    const fileGroup = dock.active()!.group;
    expect(fileGroup).not.toBe(main.group);
    placePanel(dock.api, { kind: "changes" }, { beside: true });
    expect(dock.added[1].position).toEqual({ referenceGroup: fileGroup, direction: "right" });

    const empty = fakeDock();
    placePanel(empty.api, { kind: "changes" }, { beside: true });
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
    const existing = dock.seed({ kind: "changes" });
    const target = dock.seed({ kind: "threads" }).group;
    placePanelInGroup(dock.api, { kind: "changes" }, asGroup(target));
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
