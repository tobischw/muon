// What the activity bar shows about each view, and what clicking one does. Pure.

/** Where a view's panel is: in the sidebar group, elsewhere in the dock, or not open. */
export type ViewPlace = "sidebar" | "elsewhere" | "closed";

export interface SidebarState {
  /** By view key; views not listed are closed. */
  places: Readonly<Record<string, ViewPlace>>;
  /** The view in front in the sidebar group, if any. */
  front: string | null;
  /** The sidebar group is hidden, or there is none. */
  collapsed: boolean;
}

export const NO_SIDEBAR: SidebarState = { places: {}, front: null, collapsed: true };

/** A panel of the dock, by the view key it shows. */
export interface PanelPlace {
  key: string;
  inSidebar: boolean;
}

/** Reads the state from the dock's panels. A view open twice counts where the sidebar has it. */
export function sidebarState(panels: readonly PanelPlace[], front: string | null, visible: boolean): SidebarState {
  const places: Record<string, ViewPlace> = {};
  for (const panel of panels) {
    if (places[panel.key] !== "sidebar") places[panel.key] = panel.inSidebar ? "sidebar" : "elsewhere";
  }
  return { places, front, collapsed: !visible };
}

/** Whether the view is the one the sidebar shows right now. */
export function isShown(state: SidebarState, key: string): boolean {
  return !state.collapsed && state.front === key;
}

/**
 * - `show`: bring it to the front of the sidebar, opening it there if it isn't open, and expand
 *   the sidebar.
 * - `focus`: it was dragged elsewhere; focus it there.
 * - `collapse`: it's the view on screen in the sidebar; hide the sidebar, as VS Code does.
 */
export type ClickAction = "show" | "focus" | "collapse";

export function clickAction(state: SidebarState, key: string): ClickAction {
  const place = state.places[key] ?? "closed";
  if (place === "elsewhere") return "focus";
  return isShown(state, key) ? "collapse" : "show";
}
