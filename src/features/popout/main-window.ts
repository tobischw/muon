// The main window's side of pop-outs (window-mode.ts): moving a panel or a moved-out tab into a
// window of its own, reopening the windows open at quit, taking panels back, and opening what the
// pop-outs ask for.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { toast } from "sonner";
import { openBrowser } from "@/features/browser/open";
import { isGone } from "@/features/workspace/close-deleted";
import { activeDock, mountedDocks, withDock } from "@/features/workspace/dock-registry";
import { loadLayout, removeLayout, saveLayout } from "@/features/workspace/layout-storage";
import { openAgent, openProjectThread, takeDockPanel, type TakenPanel } from "@/features/workspace/open";
import type { PanelParams } from "@/features/workspace/panels";
import { paramsOf, placePanel } from "@/features/workspace/placement";
import { trackFocus, useTabs } from "@/features/workspace/tabs-store";
import { api, onPopoutBounds, onPopoutClosed } from "@/lib/api";
import type { ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { canPopOut, popoutTabId, sortForLaunch, type Popout } from "./popouts";
import { usePopouts } from "./popouts-store";
import { onMainWindowRequest, type MainWindowRequest, type MovedPanel } from "./requests";

/** A window reports every step of a move or resize; its place is saved once it settles. */
const SAVE_BOUNDS_DELAY_MS = 400;

/** Moves a panel of the dock on screen into a window of its own. A moved-out tab's only panel takes its tab along. */
export function popOutDockPanel(panelId: string): void {
  const dock = activeDock();
  const tab = useTabs.getState().tabs.find((t) => t.id === dock?.tabId);
  if (tab?.kind === "detached" && dock?.api.panels.length === 1) {
    popOutTab(tab.id);
    return;
  }
  const taken = takeDockPanel(panelId, canPopOut);
  if (taken) openPopout(newPopout(taken));
}

/** Moves a moved-out top-level tab, with everything in its dock, into a window of its own. */
export function popOutTab(tabId: string): void {
  const tab = useTabs.getState().tabs.find((t) => t.id === tabId);
  if (tab?.kind !== "detached" || !canPopOut(tab.panel)) return;
  const popout = newPopout({ projectId: tab.projectId, panel: tab.panel, title: tab.title });
  // As it is now: a mounted dock may not have saved its latest change yet.
  const layout = mountedDocks().get(tabId)?.toJSON() ?? loadLayout(tabId);
  if (layout) saveLayout(popoutTabId(popout.id), layout);
  useTabs.getState().close(tabId);
  openPopout(popout);
}

/** ⌘K: the panel in front into a window of its own. */
export function popOutActivePanel(): void {
  const panel = activeDock()?.api.activePanel;
  if (panel) popOutDockPanel(panel.id);
}

export function canPopOutActivePanel(): boolean {
  const panel = activeDock()?.api.activePanel;
  const params = panel ? paramsOf(panel) : null;
  return params !== null && canPopOut(params);
}

/** At launch, once projects and threads are known: opens the pop-outs that were open at quit. */
export function restorePopouts(): void {
  const projects = new Set(useWorkspace.getState().projects.map((p) => p.id));
  const { reopen, forget: gone } = sortForLaunch(usePopouts.getState().popouts, projects, isGone);
  gone.forEach(forget);
  for (const popout of reopen) {
    // Kept on failure, to try again at the next launch.
    api.popoutOpen(popout.id, titleOf(popout.panel, popout.title), popout.bounds ?? null).catch((err) => console.warn("couldn't reopen a window", err));
  }
}

/** Follows the pop-outs: what they ask for, where they move, and when they're closed. Resolves to the unlisten function. */
export async function followPopouts(): Promise<UnlistenFn> {
  const saving = new Map<string, ReturnType<typeof setTimeout>>();
  const stops = await Promise.all([
    onMainWindowRequest((request) => {
      handle(request);
      bringForward();
    }),
    onPopoutClosed((id) => {
      clearTimeout(saving.get(id));
      saving.delete(id);
      forget(id);
    }),
    onPopoutBounds((id, bounds) => {
      clearTimeout(saving.get(id));
      saving.set(
        id,
        setTimeout(() => {
          saving.delete(id);
          usePopouts.getState().setBounds(id, bounds);
        }, SAVE_BOUNDS_DELAY_MS),
      );
    }),
  ]);
  return () => {
    stops.forEach((stop) => stop());
    saving.forEach((timer) => clearTimeout(timer));
  };
}

/** Puts panels back in their project's tab, kept open, the last one in front. */
export function takePanels(projectId: ProjectId, panels: readonly MovedPanel[]): void {
  const last = panels.at(-1);
  if (!last) return;
  const tabId = useTabs.getState().openProject(projectId);
  withDock(tabId, (dock) => {
    for (const { params, title } of panels) placePanel(dock, params, { keep: true, title });
    trackFocus(tabId, last.params);
  });
}

function handle(request: MainWindowRequest): void {
  const tabs = useTabs.getState();
  switch (request.type) {
    case "openAgent":
      openAgent(request.agentId, { keep: request.keep, beside: request.beside, itemKey: request.itemKey });
      break;
    case "openProjectThread":
      openProjectThread(request.projectId, request.threadId);
      break;
    case "openBrowser":
      openBrowser(request.url);
      break;
    case "openProject":
      tabs.openProject(request.projectId);
      break;
    case "openSettings":
      tabs.openSettings();
      break;
    case "openExtensions":
      tabs.openExtensions();
      break;
    case "showStart":
      tabs.showStart();
      break;
    case "detach":
      tabs.detach(request.projectId, request.panel, request.title);
      break;
    case "takePanels":
      takePanels(request.projectId, request.panels);
      break;
  }
}

function newPopout({ projectId, panel, title }: TakenPanel): Popout {
  return { id: crypto.randomUUID(), projectId, panel, title: titleOf(panel, title) };
}

/** Saved first: the window reads what it shows when it loads. */
function openPopout(popout: Popout): void {
  usePopouts.getState().add(popout);
  api.popoutOpen(popout.id, popout.title, popout.bounds ?? null).catch((err) => {
    forget(popout.id);
    takePanels(popout.projectId, [{ params: popout.panel, title: popout.title }]);
    toast.error("Couldn't open a new window", { description: String(err) });
  });
}

function forget(id: string): void {
  usePopouts.getState().remove(id);
  removeLayout(popoutTabId(id));
}

/** A thread's title as it is now; other panels keep their tab's. */
function titleOf(panel: PanelParams, fallback: string): string {
  return panel.kind === "agent" ? (useAgents.getState().agents[panel.agentId]?.info.title ?? fallback) : fallback;
}

/** A pop-out asked for something here: show this window, even if it was closed (hidden) or minimized. */
function bringForward(): void {
  const window = getCurrentWindow();
  window
    .unminimize()
    .then(() => window.show())
    .then(() => window.setFocus())
    .catch((err) => console.warn("couldn't bring the main window forward", err));
}
