// The primary sidebar: one ordinary dock group, found again by its id, that the activity bar shows
// views in and hides. Its panels stay normal dock panels, free to be dragged out, split off or
// detached, and the group itself is saved with the rest of the layout.
import { getPanelData, type DockviewApi, type DockviewGroupPanel, type IDockviewPanel, type Position } from "dockview-react";
import { SIDEBAR_GROUP_ID } from "../dock-groups";
import { hasPanelDrag, readPanelDrag } from "../drag";
import { panelKey, panelTitle, type PanelSpec } from "../panels";
import { findPanel, paramsOf, placePanel, placePanelInGroup } from "../placement";
import { clickAction, openElsewhere, type SidebarState } from "./click";
import type { DockPanel } from "./views";

/** Marks the group's element, so its tab strip can be quieted (see dock-theme.css). */
const SIDEBAR_CLASS = "muon-sidebar";
const SIDEBAR_WIDTH = 280;
/** Where a drop on a docked group's content can land, as dockview sets it up. */
const GRID_DROP_ZONES: Position[] = ["top", "bottom", "left", "right", "center"];

export function sidebarGroup(api: DockviewApi): DockviewGroupPanel | undefined {
  return api.groups.find((g) => g.id === SIDEBAR_GROUP_ID);
}

/** What the activity bar shows about the dock. */
export function readSidebar(api: DockviewApi): SidebarState {
  const sidebar = sidebarGroup(api);
  // The sidebar's own panels in tab order, then the rest.
  const ordered = [...(sidebar?.panels ?? []), ...api.panels.filter((p) => p.group !== sidebar)];
  const panels = ordered.flatMap((panel): DockPanel[] => {
    const params = paramsOf(panel);
    if (!params) return [];
    return [{ key: panelKey(params), spec: params, title: panel.api.title ?? panelTitle(params), inSidebar: panel.group === sidebar }];
  });
  const front = sidebar?.activePanel ? paramsOf(sidebar.activePanel) : null;
  return { panels, front: front && panelKey(front), collapsed: !(sidebar?.api.isVisible ?? false) };
}

/** Does what clicking the icon does (see `clickAction`). */
export function clickView(api: DockviewApi, spec: PanelSpec): void {
  if (clickAction(readSidebar(api), panelKey(spec)) === "collapse") collapseSidebar(api);
  else showView(api, spec);
}

/** Shows the view in front of the sidebar, opening it there if it isn't open anywhere. */
export function showView(api: DockviewApi, spec: PanelSpec): void {
  const group = sidebarGroup(api) ?? createSidebar(api);
  group.api.setVisible(true);
  placePanelInGroup(api, spec, group);
}

/** Whether a drag carries a panel: a dock tab, or a tree item (an agent, a file). */
export function carriesPanel(dataTransfer: DataTransfer | null): boolean {
  return Boolean(getPanelData()?.panelId) || hasPanelDrag(dataTransfer);
}

/** The panel a drag carries, on drop: the dock tab's panel, or the tree item's. */
export function droppedPanel(api: DockviewApi, dataTransfer: DataTransfer | null): PanelSpec | null {
  const id = getPanelData()?.panelId;
  const panel = id ? api.getPanel(id) : undefined;
  return panel ? paramsOf(panel) : readPanelDrag(dataTransfer);
}

/** A shortcut for a view (⌘⇧E, ⌘P): focuses it where it is if it was dragged out of the sidebar, else shows it there. */
export function revealView(api: DockviewApi, spec: PanelSpec): void {
  if (openElsewhere(readSidebar(api), panelKey(spec))) findPanel(api, spec)?.api.setActive();
  else showView(api, spec);
}

/** ⌘B: hides the sidebar, or shows it again (with Threads, if there is no sidebar yet). */
export function toggleSidebar(api: DockviewApi): void {
  const group = sidebarGroup(api);
  if (group?.api.isVisible) collapseSidebar(api);
  else if (group) group.api.setVisible(true);
  else showView(api, { kind: "threads" });
}

function collapseSidebar(api: DockviewApi): void {
  const group = sidebarGroup(api);
  if (!group) return;
  group.api.setVisible(false);
  // Leave focus on something on screen. It also means focusing a sidebar view later (⌘P, say) is
  // a change of active panel, which `followFocus` answers by showing the sidebar again.
  if (api.activeGroup === group) api.groups.find((g) => g !== group && g.api.isVisible)?.activePanel?.api.setActive();
}

/** A new, empty sidebar group at the far left of the dock. */
export function createSidebar(api: DockviewApi): DockviewGroupPanel {
  const group = api.addGroup({ id: SIDEBAR_GROUP_ID, direction: "left" });
  group.api.setSize({ width: SIDEBAR_WIDTH });
  return group;
}

/**
 * Turning the activity bar on with a layout from before it: the group holding Threads (or Files)
 * becomes the sidebar. Its panels move, in order, into a group with the sidebar's id in its place
 * and at its width; the emptied group goes away. Other groups stay as they are. A no-op when there
 * already is a sidebar, or nothing to make one of.
 */
export function adoptSidebar(api: DockviewApi): void {
  if (sidebarGroup(api)) return;
  const source = findPanel(api, { kind: "threads" })?.group ?? findPanel(api, { kind: "fileTree" })?.group;
  if (!source) return;
  const width = source.api.width;
  const front = source.activePanel;
  const group = api.addGroup({ id: SIDEBAR_GROUP_ID, referenceGroup: source, direction: "left" });
  for (const panel of [...source.panels]) panel.api.moveTo({ group, skipSetActive: true });
  front?.api.setActive();
  if (width > 0) group.api.setSize({ width });
}

/** The default layout with the activity bar: the sidebar on Threads (Files behind it), then `main`. */
export function applySidebarLayout(api: DockviewApi, main: PanelSpec): IDockviewPanel {
  api.clear();
  const sidebar = createSidebar(api);
  const threads = placePanel(api, { kind: "threads" }, { position: { referenceGroup: sidebar, direction: "within" } });
  placePanel(api, { kind: "fileTree" }, { position: { referenceGroup: sidebar, direction: "within" } });
  threads.api.setActive();
  const panel = placePanel(api, main, { keep: true, position: { referenceGroup: sidebar, direction: "right" } });
  sidebar.api.setSize({ width: SIDEBAR_WIDTH });
  panel.api.setActive();
  return panel;
}

/**
 * Keeps the dock's chrome in step with the setting: on, the sidebar group is marked for its quiet
 * tab strip and takes every drop on its content as a join; off, nothing is marked, drops split as
 * anywhere else, and a hidden sidebar is shown again, so no panel is lost.
 */
export function syncSidebarChrome(api: DockviewApi, on: boolean): void {
  for (const group of api.groups) group.element.classList.toggle(SIDEBAR_CLASS, on && group.id === SIDEBAR_GROUP_ID);
  const sidebar = sidebarGroup(api);
  if (!sidebar) return;
  // A panel dropped anywhere on the sidebar joins it. dockview would split the narrow card at its
  // edges (a fifth of each side), leaving the panel beside the sidebar rather than in it.
  sidebar.model.contentDropTarget.setTargetZones(on ? ["center"] : GRID_DROP_ZONES);
  if (!on && !sidebar.api.isVisible) sidebar.api.setVisible(true);
}

/** A sidebar view that becomes active while the sidebar is hidden (⌘P, a link) shows it again. */
export function followFocus(panel: IDockviewPanel | undefined): void {
  if (panel?.group.id === SIDEBAR_GROUP_ID && !panel.group.api.isVisible) panel.group.api.setVisible(true);
}
