// The browser's keys: ⌘L address, ⌘R reload, ⌘[ back, ⌘] forward. They're native menu items
// (src-tauri/src/menu.rs), so they work while a page has the keyboard, where the app sees no
// key events; anywhere else the app hasn't claimed the key, the menu runs it too. They act on
// the browser panel that is the active panel of the dock on screen, and nothing otherwise.
//
// Clicking into a page doesn't make its panel active: the click never reaches the app. So when
// the app's webview loses focus while the window keeps it, the panel under the pointer's last
// position is made active, as a click on it would have.
import type { BrowserCommand } from "@/lib/api";
import { activeDock } from "@/features/workspace/dock-registry";
import { shownViewIds } from "./views";

/** Must match BROWSER_COMMANDS in src-tauri/src/menu.rs. */
const MENU_COMMANDS: Record<string, BrowserCommand | "address"> = {
  browserAddress: "address",
  browserReload: "reload",
  browserBack: "back",
  browserForward: "forward",
};

export interface BrowserPanelHandle {
  /** The page's id (see `browserIdOf`). */
  viewId: string;
  /** The whole panel, chrome and page. */
  element: HTMLElement;
  focusAddress: () => void;
  run: (command: BrowserCommand) => void;
  activate: () => void;
}

/** By dock panel id. */
const panels = new Map<string, BrowserPanelHandle>();
let pointer: { x: number; y: number } | null = null;

export function registerBrowserPanel(panelId: string, handle: BrowserPanelHandle): () => void {
  if (panels.size === 0) {
    window.addEventListener("pointermove", trackPointer, { capture: true, passive: true });
    window.addEventListener("blur", onAppBlur);
  }
  panels.set(panelId, handle);
  return () => {
    if (panels.get(panelId) === handle) panels.delete(panelId);
    if (panels.size === 0) {
      window.removeEventListener("pointermove", trackPointer, { capture: true });
      window.removeEventListener("blur", onAppBlur);
    }
  };
}

/** What a native menu command does, if it's one of the browser's. */
export function browserMenuCommand(id: string): (() => void) | null {
  const command = MENU_COMMANDS[id];
  if (!command) return null;
  return () => {
    const panelId = activeDock()?.api.activePanel?.id;
    const panel = panelId ? panels.get(panelId) : undefined;
    if (!panel) return;
    if (command === "address") panel.focusAddress();
    else panel.run(command);
  };
}

function trackPointer(e: PointerEvent) {
  pointer = { x: e.clientX, y: e.clientY };
}

/** How far outside a panel the pointer may last have been seen on its way into the page. */
const SLOP = 12;

function onAppBlur() {
  if (!document.hasFocus() && document.visibilityState === "visible") pageFocused()?.activate();
}

/** The panel whose page most likely took the keyboard. */
function pageFocused(): BrowserPanelHandle | undefined {
  const shown = new Set(shownViewIds());
  const candidates = [...panels.values()].filter((p) => shown.has(p.viewId));
  const under = pointer && candidates.find((p) => contains(p.element.getBoundingClientRect(), pointer!));
  return under || (candidates.length === 1 ? candidates[0] : undefined);
}

function contains(r: DOMRect, p: { x: number; y: number }): boolean {
  return p.x >= r.left - SLOP && p.x <= r.right + SLOP && p.y >= r.top - SLOP && p.y <= r.bottom + SLOP;
}
