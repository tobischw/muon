// A pop-out window's side (window-mode.ts): it holds one top-level tab, its own, on the panel it
// was opened with. Anything that needs another top-level tab opens in the main window.
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { DockviewApi } from "dockview-react";
import { SquareArrowDownLeft } from "lucide-react";
import { useEffect } from "react";
import { activeDock } from "@/features/workspace/dock-registry";
import { takeDockPanel } from "@/features/workspace/open";
import { panelTitle } from "@/features/workspace/panels";
import { paramsOf } from "@/features/workspace/placement";
import { projectTabId, useTabs } from "@/features/workspace/tabs-store";
import type { MenuGroup } from "@/lib/menu";
import { useAgents } from "@/store/agents-store";
import { popoutTab, type PopoutTab } from "./popouts";
import { findPopout } from "./popouts-store";
import { askMainWindow, type MovedPanel } from "./requests";

export const MOVE_BACK = "Move back to main window";

type TabsState = ReturnType<typeof useTabs.getState>;

/** Makes this page pop-out `id`, before it first renders. One the main window no longer knows closes. */
export function enterPopout(id: string): void {
  const popout = findPopout(id);
  if (!popout) {
    closePopout();
    return;
  }
  const tab = popoutTab(popout);
  useTabs.setState({
    tabs: [tab],
    activeTabId: tab.id,
    activeAgent: popout.panel.kind === "agent" ? { [tab.id]: popout.panel.agentId } : {},
    activePath: {},
    ...popoutTabActions(tab),
  });
}

/**
 * The top-level tab actions in a pop-out: its one tab stays in front, closing it (⌘W) closes the
 * window, and other tabs (a project's, Settings, a panel moved to a new tab) open in the main window.
 */
function popoutTabActions(tab: PopoutTab): Partial<TabsState> {
  return {
    openProject: (projectId) => {
      askMainWindow({ type: "openProject", projectId });
      return projectTabId(projectId);
    },
    openSettings: () => askMainWindow({ type: "openSettings" }),
    openExtensions: () => askMainWindow({ type: "openExtensions" }),
    showStart: () => askMainWindow({ type: "showStart" }),
    // The new tab is the main window's; this one stays in front here.
    detach: (projectId, panel, title) => {
      askMainWindow({ type: "detach", projectId, panel, title });
      return tab.id;
    },
    close: (id) => {
      if (id === tab.id) closePopout();
    },
    // Nothing else to switch to, and no tab strip to arrange.
    activate: () => {},
    move: () => {},
    setPinned: () => {},
    reconcile: (known) => {
      if (!known.includes(tab.projectId)) closePopout();
    },
  };
}

/** Moves everything in this window's dock back to the main window, and closes it. */
export function moveBackToMain(): void {
  const tab = ownTab();
  const dock = activeDock();
  if (tab) askMainWindow({ type: "takePanels", projectId: tab.projectId, panels: dock ? panelsToMove(dock.api) : [] });
  closePopout();
}

/** Moves one panel of this window's dock to the main window. With nothing left, the window closes. */
export function moveToMain(panelId: string): void {
  const taken = takeDockPanel(panelId);
  if (!taken) return;
  askMainWindow({ type: "takePanels", projectId: taken.projectId, panels: [{ params: taken.panel, title: taken.title }] });
  if (activeDock()?.api.panels.length === 0) closePopout();
}

/** A dock's panels, kept open, the one in front last so it's in front where they go. */
export function panelsToMove(dock: Pick<DockviewApi, "panels" | "activePanel">): MovedPanel[] {
  const front = dock.activePanel;
  const ordered = [...dock.panels.filter((p) => p !== front), ...(front ? [front] : [])];
  return ordered.flatMap((panel) => {
    const params = paramsOf(panel);
    return params ? [{ params: { ...params, preview: false }, title: panel.api.title ?? panelTitle(params) }] : [];
  });
}

export function closePopout(): void {
  getCurrentWindow()
    .close()
    .catch((err) => console.warn("couldn't close the window", err));
}

/** The title bar's right-click menu. */
export function popoutTitleMenu(): MenuGroup[] {
  return [[{ label: MOVE_BACK, icon: SquareArrowDownLeft, onSelect: moveBackToMain }], [{ label: "Close window", shortcut: "⌘W", onSelect: closePopout }]];
}

/**
 * The window's title: its thread's, as it changes, else its panel's. The window takes it too, for
 * the Window menu, Mission Control and ⌘`.
 */
export function usePopoutTitle(): string {
  const tab = useTabs((s) => s.tabs[0]);
  const agentTitle = useAgents((s) => (tab?.kind === "detached" && tab.panel.kind === "agent" ? s.agents[tab.panel.agentId]?.info.title : undefined));
  const title = agentTitle ?? (tab?.kind === "detached" ? tab.title : "");
  useEffect(() => {
    if (title) getCurrentWindow().setTitle(title).catch(() => {});
  }, [title]);
  return title;
}

function ownTab(): PopoutTab | undefined {
  const tab = useTabs.getState().tabs[0];
  return tab?.kind === "detached" ? tab : undefined;
}
