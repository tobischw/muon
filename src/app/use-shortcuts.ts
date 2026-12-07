import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { stopAgent } from "@/features/chat/actions";
import { openFolder } from "@/features/projects/open-folder";
import { findFile, openNewThread, openView, searchCode, toggleActiveSidebar } from "@/features/workspace/open";
import { activityBarOn } from "@/features/workspace/sidebar/setting";
import { useTabs } from "@/features/workspace/tabs-store";
import { isActive } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useUi } from "@/store/ui";
import { openPreferences } from "@/features/preferences";
import { openExtensions } from "@/features/extensions/view";
import { checkFromMenu } from "@/features/updates/store";
import { openTerminal } from "@/features/processes/actions";
import { inTerminal, isNewTerminalKey } from "@/features/processes/terminal/keys";
import { browserMenuCommand } from "@/features/browser/shortcuts";
import { stopFollowing } from "@/features/multiplayer/follow-store";
import { windowLabel } from "@/features/popout/window-mode";

/** Must match MENU_COMMAND in src-tauri/src/menu.rs. */
const MENU_COMMAND = "muon://menu-command";

/** How long after ⌘K a second key makes a chord, as in VS Code. */
const CHORD_MS = 1500;
let chordStartedAt = -Infinity;

/**
 * App-wide keys. ⌘K palette · ⌘K ⌘T color theme · ⌘N new thread · ⌘T open folder · ⌘W close tab ·
 * ⌘1…9 switch tab · ⌘P find file · ⌘⇧F search code · ⌘⇧E files · ⌘⇧X extensions · ⌘, settings ·
 * ⌃` new terminal (also from inside one) · Esc stops the focused agent. With the activity bar on,
 * ⌘B hides or shows the sidebar. The browser panel's ⌘L, ⌘R, ⌘[ and ⌘] are menu items only (see
 * features/browser/shortcuts).
 *
 * Ctrl works like ⌘ except in a focused terminal, where it goes to the program.
 *
 * Keys are caught in the capture phase, before editors like Monaco (which uses ⌘K for
 * chords) can claim them. ⌘K and ⌘, are also native menu items, so they work where key
 * events never reach the app, such as sandboxed previews; a key handled here is marked
 * handled, so macOS doesn't also run the menu item.
 */
export function useShortcuts() {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isNewTerminalKey(e)) {
        e.preventDefault();
        e.stopPropagation();
        openTerminal();
      } else if (e.metaKey || (e.ctrlKey && !inTerminal(e.target))) {
        // In a terminal, Ctrl keys are the program's (^K, ^W, ^P…); ⌘ keys stay the app's.
        const action = commandFor(e.key.toLowerCase(), e.shiftKey);
        if (action) {
          e.preventDefault();
          e.stopPropagation();
          action();
        }
      } else if (e.key === "Escape" && !e.defaultPrevented && !isTyping(e.target) && !document.querySelector('[role="dialog"]')) {
        // Following someone, Esc stops that first, never the agent too.
        if (!stopFollowing()) stopFocusedAgent();
      }
    };
    window.addEventListener("keydown", onKeyDown, { capture: true });
    // Menu commands go to the window in front (src-tauri/src/menu.rs): this one, or a pop-out.
    const unlisten = listen<string>(MENU_COMMAND, (e) => menuCommand(e.payload)?.(), { target: windowLabel() });
    return () => {
      window.removeEventListener("keydown", onKeyDown, { capture: true });
      void unlisten.then((stop) => stop());
    };
  }, []);
}

function menuCommand(id: string): (() => void) | null {
  switch (id) {
    case "palette":
      return commandFor("k", false);
    case "settings":
      return openPreferences;
    case "checkForUpdates":
      return checkFromMenu;
    default:
      return browserMenuCommand(id);
  }
}

function commandFor(key: string, shift: boolean): (() => void) | null {
  const tabs = useTabs.getState();
  const ui = useUi.getState();
  if (/^[1-9]$/.test(key)) {
    const tab = tabs.tabs[Number(key) - 1];
    return tab ? () => tabs.activate(tab.id) : null;
  }
  if (shift) {
    if (key === "f") return searchCode;
    if (key === "e") return () => openView({ kind: "fileTree" });
    if (key === "x") return () => openExtensions({ list: "installed" });
    return null;
  }
  const chord = performance.now() - chordStartedAt < CHORD_MS;
  switch (key) {
    case "k":
      return () => {
        chordStartedAt = performance.now();
        ui.setPaletteOpen(!ui.paletteOpen);
      };
    case "n":
      return openNewThread;
    case "t":
      return () => {
        chordStartedAt = -Infinity;
        if (chord) ui.openPalette("colorTheme");
        else void openFolder();
      };
    case "w":
      return tabs.activeTabId ? () => tabs.close(tabs.activeTabId!) : null;
    case "p":
      return findFile;
    case "b":
      return activityBarOn() ? toggleActiveSidebar : null;
    case ",":
      return openPreferences;
    default:
      return null;
  }
}

function stopFocusedAgent() {
  const { activeTabId, activeAgent } = useTabs.getState();
  const agentId = activeTabId ? activeAgent[activeTabId] : undefined;
  const agent = agentId ? useAgents.getState().agents[agentId] : undefined;
  if (agent && isActive(agent.status)) void stopAgent(agent.info.id);
}

function isTyping(target: EventTarget | null): boolean {
  return target instanceof HTMLElement && (target.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName));
}
