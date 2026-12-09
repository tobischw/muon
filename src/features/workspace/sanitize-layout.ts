// Saved layouts can predate this version: their panels' params may need migrating, and they can
// name panels this version no longer has. Dropping just those keeps the rest of the layout.
import type { SerializedDockview } from "dockview-react";

type GridNode = SerializedDockview["grid"]["root"];
type GroupState = Exclude<GridNode["data"], GridNode[]>;
/** A floating or popout window: one group, or a grid of them. */
interface DockWindow {
  data?: GroupState;
  grid?: { root: GridNode };
}

/**
 * Migrates old panel params, removes panels `keep` rejects (a kind that no longer exists, or a
 * thread that was deleted), then the groups and splits they leave empty.
 */
export function sanitizeLayout(
  saved: SerializedDockview,
  keep: (component: string, params: Record<string, unknown> | undefined) => boolean,
): SerializedDockview {
  const layout = migrateSourceControl(migrateTabFlags(saved));
  const panels = Object.fromEntries(
    Object.entries(layout.panels).filter(
      ([, panel]) => panel.contentComponent !== undefined && keep(panel.contentComponent, panel.params),
    ),
  );
  if (Object.keys(panels).length === Object.keys(layout.panels).length) return layout;

  const groupIds = new Set<string>();
  const cleanGroup = (group: GroupState): GroupState | null => {
    const views = group.views.filter((id) => id in panels);
    if (views.length === 0) return null;
    groupIds.add(group.id);
    return {
      ...group,
      views,
      activeView: group.activeView && views.includes(group.activeView) ? group.activeView : views[0],
      tabGroups: group.tabGroups
        ?.map((tabGroup) => ({ ...tabGroup, panelIds: tabGroup.panelIds.filter((id) => views.includes(id)) }))
        .filter((tabGroup) => tabGroup.panelIds.length > 0),
    };
  };
  const cleanNode = (node: GridNode): GridNode | null => {
    if (!Array.isArray(node.data)) {
      const data = cleanGroup(node.data);
      return data && { ...node, data };
    }
    const data = node.data.map(cleanNode).filter((child): child is GridNode => child !== null);
    return data.length > 0 ? { ...node, data } : null;
  };
  const cleanWindow = <W extends DockWindow>(win: W): W | null => {
    if (win.data) {
      const data = cleanGroup(win.data);
      return data && { ...win, data };
    }
    if (win.grid) {
      const root = cleanNode(win.grid.root);
      return root && { ...win, grid: { ...win.grid, root } };
    }
    return win;
  };

  const { root } = layout.grid;
  // The root split stays, if empty: that's how an empty dock is saved.
  const grid = { ...layout.grid, root: cleanNode(root) ?? { ...root, data: [] } };
  const floatingGroups = layout.floatingGroups?.map(cleanWindow).filter((w) => w !== null);
  const popoutGroups = layout.popoutGroups?.map(cleanWindow).filter((w) => w !== null);
  const activeGroup = layout.activeGroup && groupIds.has(layout.activeGroup) ? layout.activeGroup : undefined;
  return { ...layout, panels, grid, floatingGroups, popoutGroups, activeGroup };
}

/**
 * Before tabs could be pinned, `pinned` meant kept open, the opposite of today's `preview`.
 * Params from then have no `preview`, which every panel has now.
 */
function migrateTabFlags(layout: SerializedDockview): SerializedDockview {
  const panels = Object.fromEntries(
    Object.entries(layout.panels).map(([id, panel]) => {
      if (!panel.params || "preview" in panel.params) return [id, panel];
      const { pinned, ...spec } = panel.params;
      return [id, { ...panel, params: { ...spec, preview: pinned === false } }];
    }),
  );
  return { ...layout, panels };
}

/**
 * Changes and Git were one panel, `sourceControl`, with a toggle between the thread's changes and
 * the project's branches. An old `changes` or `git` panel becomes one of those; a layout with both
 * keeps one, the changes one, since that's what a thread's work is.
 */
function migrateSourceControl(layout: SerializedDockview): SerializedDockview {
  // A layout with both keeps the changes panel: it shows the thread's work, the fuller view.
  const keepChanges = Object.values(layout.panels).some((panel) => panel.params?.kind === "changes");
  const panels = Object.fromEntries(
    Object.entries(layout.panels)
      .filter(([, panel]) => !(keepChanges && panel.params?.kind === "git"))
      .map(([id, panel]): [string, (typeof layout.panels)[string]] => {
        const { kind, ...rest } = panel.params ?? {};
        if (kind !== "changes" && kind !== "git") return [id, panel];
        return [id, { ...panel, contentComponent: "sourceControl", params: { ...rest, kind: "sourceControl" } }];
      }),
  );
  return { ...layout, panels };
}
