// What the sidebar shows, and what clicking an icon of the activity bar does. Pure.
import type { DockPanel } from "./views";

export interface SidebarState {
  /** Every panel of the dock, in the sidebar's tab order first. */
  panels: readonly DockPanel[];
  /** The key of the panel in front in the sidebar group, if any. */
  front: string | null;
  /** The sidebar group is hidden, or there is none. */
  collapsed: boolean;
}

export const NO_SIDEBAR: SidebarState = { panels: [], front: null, collapsed: true };

/** Whether the item is what the sidebar shows right now. */
export function isShown(state: SidebarState, key: string): boolean {
  return !state.collapsed && state.front === key;
}

/** Whether the item's panel is in the sidebar group, shown or not. */
export function inSidebar(state: SidebarState, key: string): boolean {
  return state.panels.some((p) => p.inSidebar && p.key === key);
}

/** Whether the panel is open somewhere other than the sidebar, and not in it. */
export function openElsewhere(state: SidebarState, key: string): boolean {
  return !inSidebar(state, key) && state.panels.some((p) => p.key === key);
}

/**
 * - `show`: bring it to the front of the sidebar, opening it there if it isn't open, and expand
 *   the sidebar.
 * - `collapse`: it's what the sidebar shows; hide the sidebar, as VS Code does.
 */
export type ClickAction = "show" | "collapse";

export function clickAction(state: SidebarState, key: string): ClickAction {
  return isShown(state, key) ? "collapse" : "show";
}
