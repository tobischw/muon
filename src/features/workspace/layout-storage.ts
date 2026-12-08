// Each top-level tab's dock layout, serialized to localStorage.
import type { SerializedDockview } from "dockview-react";
import { isPanelParams, type PanelParams } from "./panels";

const key = (tabId: string) => `muon.layout.${tabId}`;

export function loadLayout(tabId: string): SerializedDockview | null {
  try {
    const raw = localStorage.getItem(key(tabId));
    return raw ? (JSON.parse(raw) as SerializedDockview) : null;
  } catch {
    return null;
  }
}

export function saveLayout(tabId: string, layout: SerializedDockview): void {
  try {
    localStorage.setItem(key(tabId), JSON.stringify(layout));
  } catch {
    // Losing a layout only means the tab opens with its default layout next time.
  }
}

export function removeLayout(tabId: string): void {
  try {
    localStorage.removeItem(key(tabId));
    localStorage.removeItem(key(beforeId(tabId)));
  } catch {
    // Nothing to clean up if storage is unavailable.
  }
}

/** Where the layout a tab had before a layout profile replaced it is kept, for Undo layout. */
const beforeId = (tabId: string) => `${tabId}:before`;

export function saveLayoutBefore(tabId: string, layout: SerializedDockview): void {
  saveLayout(beforeId(tabId), layout);
}

export function loadLayoutBefore(tabId: string): SerializedDockview | null {
  return loadLayout(beforeId(tabId));
}

/** Forgets the layout kept for Undo layout, once it has been put back. */
export function forgetLayoutBefore(tabId: string): void {
  try {
    localStorage.removeItem(key(beforeId(tabId)));
  } catch {
    // Nothing to forget if storage is unavailable.
  }
}

/** Whether a saved layout contains a panel matching `test`. */
export function layoutHasPanel(tabId: string, test: (params: PanelParams) => boolean): boolean {
  const layout = loadLayout(tabId);
  return Object.values(layout?.panels ?? {}).some((panel) => isPanelParams(panel.params) && test(panel.params));
}

/** Where the user last dragged each kind of panel, when that isn't its home (see `panel-places`). */
const PLACES_KEY = "muon.panelPlaces";

export function loadPanelPlaces(): Record<string, string> {
  try {
    const raw = localStorage.getItem(PLACES_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : null;
    return typeof parsed === "object" && parsed !== null ? (parsed as Record<string, string>) : {};
  } catch {
    return {};
  }
}

export function savePanelPlaces(places: Record<string, string>): void {
  try {
    if (Object.keys(places).length === 0) localStorage.removeItem(PLACES_KEY);
    else localStorage.setItem(PLACES_KEY, JSON.stringify(places));
  } catch {
    // Forgetting a place only means the panel opens at its home next time.
  }
}
