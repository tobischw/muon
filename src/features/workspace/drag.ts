// Dragging tree items (agents, files) into the dock or onto the top-level tab strip.
import type { DragEvent } from "react";
import { isPanelParams, type PanelSpec } from "./panels";

const PANEL_DRAG = "application/x-muon-panel";

export function startPanelDrag(e: DragEvent, spec: PanelSpec): void {
  e.dataTransfer.setData(PANEL_DRAG, JSON.stringify(spec));
  e.dataTransfer.effectAllowed = "copyMove";
}

/** Usable while dragging, when only the types are readable. */
export function hasPanelDrag(dataTransfer: DataTransfer | null): boolean {
  return dataTransfer?.types.includes(PANEL_DRAG) ?? false;
}

/**
 * Marks an element that takes dropped tree items itself instead of the dock opening a panel: a chat
 * composer inserts the path, the threads tree files a thread into a folder.
 */
export const REFERENCE_DROP_ATTR = "data-reference-drop";

export function isOverReferenceDrop(e: Event): boolean {
  return e.target instanceof Element && e.target.closest(`[${REFERENCE_DROP_ATTR}]`) !== null;
}

/** Readable only on drop. */
export function readPanelDrag(dataTransfer: DataTransfer | null): PanelSpec | null {
  try {
    const value: unknown = JSON.parse(dataTransfer?.getData(PANEL_DRAG) ?? "");
    return isPanelParams(value) ? value : null;
  } catch {
    return null;
  }
}
