import { useEffect } from "react";

/**
 * Keeps the webview's own context menu (Reload, Inspect…) out of the app. It still shows
 * in text fields and on selected text, where its Copy and Paste are what people want.
 * Our menus (ContextMenuFor) have already prevented the default by the time this runs.
 *
 * In development, ⌥-right-click is the way through: it skips the app's menus and shows the
 * webview's, with Inspect Element. (View → Web Inspector, ⌥⌘I, opens the inspector directly.)
 * Release builds have no inspector, so there it's an ordinary right-click.
 */
export function useNativeMenuGuard() {
  useEffect(() => {
    // Capture on window runs before React sees the event, so no app menu opens.
    const onCapture = (e: MouseEvent) => {
      if (import.meta.env.DEV && e.altKey) e.stopPropagation();
    };
    const onContextMenu = (e: MouseEvent) => {
      if (!e.defaultPrevented && !isEditable(e.target) && !isSelected(e.target)) e.preventDefault();
    };
    window.addEventListener("contextmenu", onCapture, { capture: true });
    window.addEventListener("contextmenu", onContextMenu);
    return () => {
      window.removeEventListener("contextmenu", onCapture, { capture: true });
      window.removeEventListener("contextmenu", onContextMenu);
    };
  }, []);
}

function isEditable(target: EventTarget | null): boolean {
  return target instanceof HTMLElement && (target.isContentEditable || target.closest("input, textarea") !== null);
}

/** Right-clicked on selected text. */
function isSelected(target: EventTarget | null): boolean {
  const selection = window.getSelection();
  return target instanceof Node && selection !== null && !selection.isCollapsed && selection.containsNode(target, true);
}
