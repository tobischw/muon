// Focus mode: a panel's group fills the whole dock, for a closer look at one thing. It's dockview's
// maximize, so the layout around it stays as it was and comes back on the second toggle or Esc.
import type { DockviewApi } from "dockview-react";

/** What focus mode needs of a dock panel's api. */
export interface FocusablePanel {
  isMaximized(): boolean;
  maximize(): void;
  exitMaximized(): void;
  setActive(): void;
}

/** Fills the dock with the panel's group, in front, or puts the layout back. */
export function toggleFocusMode(panel: FocusablePanel): void {
  if (panel.isMaximized()) {
    panel.exitMaximized();
    return;
  }
  panel.setActive();
  panel.maximize();
}

/** Leaves focus mode if the dock is in it; whether it was. */
export function exitFocusMode(api: Pick<DockviewApi, "hasMaximizedGroup" | "exitMaximizedGroup">): boolean {
  if (!api.hasMaximizedGroup()) return false;
  api.exitMaximizedGroup();
  return true;
}

/** A keypress, as far as Esc handling needs it. */
export interface KeyFacts {
  key: string;
  defaultPrevented: boolean;
  target: EventTarget | null;
}

/**
 * Whether an Esc leaves focus mode: not one a menu or dialog already handled, and not typed into a
 * field, an editor or a terminal, where Esc means something of its own.
 */
export function escapeLeavesFocus(e: KeyFacts): boolean {
  if (e.key !== "Escape" || e.defaultPrevented) return false;
  const target = e.target as { tagName?: string; isContentEditable?: boolean } | null;
  return !target?.isContentEditable && !["INPUT", "TEXTAREA", "SELECT"].includes(target?.tagName ?? "");
}
