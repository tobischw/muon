import { Orientation, type SerializedDockview } from "dockview-react";
import { describe, expect, it } from "vitest";
import { sanitizeLayout } from "./sanitize-layout";

const known = (component: string) => component !== "gone";

const panel = (id: string, component: string) => ({ id, contentComponent: component, tabComponent: "panel", title: id });

/** [threads] | [agent] | [project, gone] over [gone]: the old default layout with a removed kind. */
function layout(): SerializedDockview {
  return {
    grid: {
      root: {
        type: "branch",
        size: 600,
        data: [
          { type: "leaf", size: 280, data: { id: "nav", views: ["threads"], activeView: "threads" } },
          { type: "leaf", size: 600, data: { id: "main", views: ["agent"], activeView: "agent" } },
          {
            type: "branch",
            size: 380,
            data: [
              { type: "leaf", size: 360, data: { id: "side", views: ["project", "gone1"], activeView: "gone1" } },
              { type: "leaf", size: 240, data: { id: "shelf", views: ["gone2"], activeView: "gone2" } },
            ],
          },
        ],
      },
      width: 1260,
      height: 600,
      orientation: Orientation.HORIZONTAL,
    },
    panels: {
      threads: panel("threads", "threads"),
      agent: panel("agent", "agent"),
      project: panel("project", "project"),
      gone1: panel("gone1", "gone"),
      gone2: panel("gone2", "gone"),
    },
    activeGroup: "shelf",
  };
}

describe("sanitizeLayout", () => {
  it("returns a layout with only known panels as is", () => {
    const clean = sanitizeLayout(layout(), () => true);
    expect(clean).toEqual(layout());
  });

  it("drops unknown panels, the groups they empty and the stale active group", () => {
    const clean = sanitizeLayout(layout(), known);
    expect(Object.keys(clean.panels)).toEqual(["threads", "agent", "project"]);
    expect(clean.grid.root.data).toHaveLength(3);
    expect(clean.grid.root.data).toContainEqual({
      type: "branch",
      size: 380,
      data: [{ type: "leaf", size: 360, data: { id: "side", views: ["project"], activeView: "project" } }],
    });
    expect(clean.activeGroup).toBeUndefined();
  });

  it("keeps an empty root when nothing known is left", () => {
    const clean = sanitizeLayout(layout(), () => false);
    expect(clean.panels).toEqual({});
    expect(clean.grid.root).toMatchObject({ type: "branch", data: [] });
  });

  it("drops floating groups left empty", () => {
    const saved: SerializedDockview = {
      ...layout(),
      floatingGroups: [
        { data: { id: "f1", views: ["gone1"] }, position: { top: 0, left: 0, width: 100, height: 100 } },
        { data: { id: "f2", views: ["threads", "gone2"] }, position: { top: 0, left: 0, width: 100, height: 100 } },
      ],
    };
    const clean = sanitizeLayout(saved, known);
    expect(clean.floatingGroups?.map((f) => f.data?.views)).toEqual([["threads"]]);
  });

  it("migrates the old pinned flag, which meant kept open, to preview", () => {
    const saved = layout();
    saved.panels.agent.params = { kind: "agent", agentId: "a1", pinned: true };
    saved.panels.project.params = { kind: "file", agentId: "a1", path: "x.ts", pinned: false };
    saved.panels.threads.params = { kind: "threads", preview: false, pinned: true };
    const clean = sanitizeLayout(saved, () => true);
    expect(clean.panels.agent.params).toEqual({ kind: "agent", agentId: "a1", preview: false });
    expect(clean.panels.project.params).toEqual({ kind: "file", agentId: "a1", path: "x.ts", preview: true });
    // Already current: a pinned tab stays pinned.
    expect(clean.panels.threads.params).toEqual({ kind: "threads", preview: false, pinned: true });
  });
});
