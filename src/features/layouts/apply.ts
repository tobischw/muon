// Builds a resolved layout in a dock with dockview's API, and takes it back. The panels the layout
// doesn't mention stay open, where they'd open by default.
import type { DockviewApi, DockviewGroupPanel, SerializedDockview } from "dockview-react";
import { panelKey, type PanelSpec } from "@/features/workspace/panels";
import { findPanel, paramsOf, placePanel } from "@/features/workspace/placement";
import { sanitizeLayout } from "@/features/workspace/sanitize-layout";
import { createSidebar, sidebarGroup } from "@/features/workspace/sidebar/sidebar-group";
import { placedPanels, shares, type ResolvedLayout, type ResolvedNode } from "./resolve";

/** The left group's width, as the default layouts have it. */
const SIDEBAR_WIDTH = 280;

export interface ApplyOptions {
  /** With the activity bar, the left group is its sidebar; without, a plain group. */
  activityBar: boolean;
  /** Tab titles for panels that can't name themselves (agents take theirs from the agents store). */
  titleOf?: (spec: PanelSpec) => string | undefined;
}

export function applyLayout(api: DockviewApi, layout: ResolvedLayout, options: ApplyOptions): void {
  const placed = new Set(placedPanels(layout).map(panelKey));
  const leftovers = api.panels.flatMap((panel) => {
    const params = paramsOf(panel);
    return params && !placed.has(panelKey(params)) ? [{ params, title: panel.api.title }] : [];
  });
  const place = (spec: PanelSpec, group: DockviewGroupPanel) =>
    placePanel(api, spec, { keep: true, title: options.titleOf?.(spec), position: { referenceGroup: group, direction: "within" } });

  api.clear();
  const sidebar = options.activityBar ? createSidebar(api) : api.addGroup({ direction: "left" });
  layout.sidebar.forEach((spec) => place(spec, sidebar));
  sidebar.panels[0]?.api.setActive();

  const firstGroups = new Map<ResolvedNode, DockviewGroupPanel>();
  build(layout.main, api.addGroup({ referenceGroup: sidebar, direction: "right" }));

  // Pinned tabs stay pinned: the flag travels with the rest of the params.
  for (const { params, title } of leftovers) {
    const { preview, ...spec } = params;
    placePanel(api, spec as PanelSpec, { keep: !preview, title });
  }

  // Before the dock is measured (a hidden tab) the splits stay even.
  if (api.width > 0 && api.height > 0) {
    sidebar.api.setSize({ width: SIDEBAR_WIDTH });
    size(layout.main, Math.max(api.width - SIDEBAR_WIDTH, 0), api.height);
  }
  findPanel(api, layout.focus)?.api.setActive();

  /**
   * Fills `group` with `node`. A split first makes one group per child, side by side or stacked,
   * and only then fills each: a child that splits again then splits only its own group.
   */
  function build(node: ResolvedNode, group: DockviewGroupPanel): void {
    firstGroups.set(node, group);
    if (node.kind === "group") {
      node.panels.forEach((spec) => place(spec, group));
      group.panels[0]?.api.setActive();
      return;
    }
    const direction = node.split === "row" ? "right" : "below";
    const groups = [group];
    for (let i = 1; i < node.children.length; i++) groups.push(api.addGroup({ referenceGroup: groups[i - 1], direction }));
    node.children.forEach((child, i) => build(child, groups[i]));
  }

  /** Gives each child of a split its share of the split's `width` × `height`, outside in. */
  function size(node: ResolvedNode, width: number, height: number): void {
    if (node.kind === "group") return;
    const row = node.split === "row";
    const fractions = shares(node.children);
    node.children.forEach((child, i) => {
      const [w, h] = row ? [width * fractions[i], height] : [width, height * fractions[i]];
      // The last child takes what's left.
      if (i < node.children.length - 1) firstGroups.get(child)?.api.setSize(row ? { width: Math.round(w) } : { height: Math.round(h) });
      size(child, w, h);
    });
  }
}

/** Puts a layout saved before applying one back, minus panels `keep` rejects (deleted threads). */
export function restoreLayout(
  api: DockviewApi,
  saved: SerializedDockview,
  keep: (component: string, params: Record<string, unknown> | undefined) => boolean,
): void {
  api.fromJSON(sanitizeLayout(saved, keep));
}

/**
 * Whether the dock still looks as a new tab starts: Threads and Files in the sidebar, and one
 * group of threads beside it. Only then may a project's files suggest a layout on their own.
 */
export function isUntouched(api: DockviewApi): boolean {
  const sidebar = sidebarGroup(api) ?? findPanel(api, { kind: "threads" })?.group;
  if (api.groups.filter((g) => g !== sidebar).length > 1) return false;
  return api.panels.every((panel) => {
    const kind = paramsOf(panel)?.kind;
    return panel.group === sidebar ? kind === "threads" || kind === "fileTree" : kind === "agent" || kind === "newThread";
  });
}

/** The group whose panels button carries an offer: the one with a thread in front, else the first beside the sidebar. */
export function offerGroup(api: DockviewApi): DockviewGroupPanel | undefined {
  const sidebar = sidebarGroup(api);
  const groups = api.groups.filter((g) => g !== sidebar);
  const showsThread = (g: DockviewGroupPanel) => {
    const kind = g.activePanel ? paramsOf(g.activePanel)?.kind : undefined;
    return kind === "agent" || kind === "newThread";
  };
  return groups.find(showsThread) ?? groups[0];
}
