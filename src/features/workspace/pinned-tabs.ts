// Browser-style pinned tabs: they lead their strip and have no close button.
import type { DockviewApi, IDockviewPanel, IDockviewPanelHeaderProps } from "dockview-react";
import type { PanelParams } from "./panels";
import { paramsOf } from "./placement";

/** `items` with the pinned ones first, both parts in their original order. */
export function pinnedFirst<T>(items: readonly T[], isPinned: (item: T) => boolean): T[] {
  return [...items.filter(isPinned), ...items.filter((item) => !isPinned(item))];
}

export function isPinnedPanel(panel: IDockviewPanel): boolean {
  return paramsOf(panel)?.pinned === true;
}

/** Pins or unpins a dock tab; the dock moves it into place. A pinned tab is never a preview. */
export function setTabPinned(api: IDockviewPanelHeaderProps["api"], params: PanelParams, pinned: boolean): void {
  // dockview drops parameters set to undefined, so unpinning leaves no flag behind.
  api.updateParameters(pinned ? { ...params, pinned: true, preview: false } : { ...params, pinned: undefined });
}

/**
 * Moves pinned tabs back in front of unpinned ones in every group. Run after any layout
 * change, since pinning, unpinning, drops at an index and tab drags can all break the order.
 */
export function keepPinnedFirst(api: DockviewApi): void {
  for (const group of api.groups) {
    // Fixing from the front only ever moves a tab earlier, so earlier slots stay put.
    pinnedFirst(group.panels, isPinnedPanel).forEach((panel, index) => {
      if (group.panels[index] !== panel) panel.api.moveTo({ index, skipSetActive: true });
    });
  }
}
