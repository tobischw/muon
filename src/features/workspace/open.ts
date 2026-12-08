// Opening things anywhere in the app: routes to the right top-level tab, then places the panel.
import { toast } from "sonner";
import { focusPopoutShowing } from "@/features/popout/popouts-store";
import { askMainWindow } from "@/features/popout/requests";
import { isMainWindow } from "@/features/popout/window-mode";
import type { AgentId, ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useFocus } from "@/store/focus";
import { applyProjectLayout } from "./default-layout";
import { activeDock, mountedDocks, withDock } from "./dock-registry";
import { toggleFocusMode } from "./focus-mode";
import { layoutHasPanel } from "./layout-storage";
import { panelTitle, type FileTarget, type PanelParams, type PanelSpec } from "./panels";
import { paramsOf, placePanel, type OpenOptions } from "./placement";
import { activityBarOn } from "./sidebar/setting";
import { revealView, toggleSidebar } from "./sidebar/sidebar-group";
import { projectOf, projectTabId, trackFocus, useTabs } from "./tabs-store";

/** Opens a panel in the active top-level tab. */
export function openPanel(spec: PanelSpec, options?: OpenOptions): void {
  const tabId = useTabs.getState().activeTabId;
  if (!tabId) return;
  withDock(tabId, (api) => {
    placePanel(api, spec, options);
    trackFocus(tabId, spec);
  });
}

/**
 * Opens or focuses an agent: in the tab already showing it, else in its project's tab.
 * With `itemKey`, its transcript scrolls to that item. A pop-out window focuses it if it shows
 * it; otherwise the main window opens it. The main window brings forward a pop-out showing it,
 * unless the dock on screen shows it too.
 */
export function openAgent(agentId: AgentId, options: { keep?: boolean; beside?: boolean; itemKey?: string } = {}): void {
  const agent = useAgents.getState().agents[agentId];
  if (!agent) return;
  const tabs = useTabs.getState();
  const shown = tabShowing(agentId);
  if (!shown && !isMainWindow()) {
    askMainWindow({ type: "openAgent", agentId, ...options });
    return;
  }
  if (isMainWindow() && !onScreen(agentId) && focusPopoutShowing(agentId, () => openAgent(agentId, options))) return;
  const tabId = shown ?? tabs.openProject(agent.info.projectId);
  tabs.activate(tabId);
  withDock(tabId, (api) => {
    const spec: PanelSpec = { kind: "agent", agentId };
    placePanel(api, spec, { keep: options.keep, beside: options.beside, title: agent.info.title });
    trackFocus(tabId, spec);
  });
  if (options.itemKey) useFocus.getState().focusTranscriptItem(agentId, options.itemKey);
}

/** Opens a file of the active thread's worktree, optionally at a line. */
export function openFile(path: string, options: { keep?: boolean; target?: FileTarget } = {}): void {
  const threadId = activeThreadId();
  if (!threadId) {
    toast("Open a thread to browse its files");
    return;
  }
  openPanel({ kind: "file", agentId: threadId, path, target: options.target }, { keep: options.keep });
}

export function openNewThread(): void {
  const tabs = useTabs.getState();
  // Settings, Extensions and the start screen have no dock, so the thread starts in a project's tab.
  if (!projectOf(tabs.tabs.find((t) => t.id === tabs.activeTabId))) {
    const project = tabs.tabs.find((t) => t.kind === "project");
    if (project) tabs.activate(project.id);
    else tabs.showStart();
  }
  openPanel({ kind: "newThread" }, { keep: true });
  useFocus.getState().focusInput("composer");
}

/** Starting a project from a prompt: the new-thread panel's project mode in a project tab, else the start screen. */
export function openNewProject(): void {
  const tabs = useTabs.getState();
  const tab = tabs.tabs.find((t) => t.id === tabs.activeTabId);
  if (tab?.kind === "project") openPanel({ kind: "newThread", newProject: true }, { keep: true });
  else tabs.showStart();
  useFocus.getState().focusInput("composer");
}

/** Opens a project's tab on one of its threads, kept open. Works before the thread's events arrive. */
export function openProjectThread(projectId: ProjectId, threadId: AgentId): void {
  if (!isMainWindow()) {
    askMainWindow({ type: "openProjectThread", projectId, threadId });
    return;
  }
  const tabs = useTabs.getState();
  const tabId = projectTabId(projectId);
  // A tab without a saved layout starts on its active agent.
  tabs.setActiveAgent(tabId, threadId);
  tabs.openProject(projectId);
  withDock(tabId, (api) => placePanel(api, { kind: "agent", agentId: threadId }, { keep: true }));
}

/**
 * Shows one of the activity bar's views. With the bar on, in a project tab, that's in the sidebar,
 * or where it was dragged to; otherwise wherever it opens without the bar.
 */
export function openView(spec: PanelSpec): void {
  const tabs = useTabs.getState();
  const tab = tabs.tabs.find((t) => t.id === tabs.activeTabId);
  if (tab?.kind !== "project" || !activityBarOn()) {
    openPanel(spec);
    return;
  }
  withDock(tab.id, (api) => {
    revealView(api, spec);
    trackFocus(tab.id, spec);
  });
}

/** ⌘B: hides or shows the active project tab's sidebar. */
export function toggleActiveSidebar(): void {
  const dock = activeDock();
  const tab = useTabs.getState().tabs.find((t) => t.id === dock?.tabId);
  if (dock && tab?.kind === "project" && activityBarOn()) toggleSidebar(dock.api);
}

/** ⌘P: shows the file tree and focuses its filter. */
export function findFile(): void {
  openView({ kind: "fileTree" });
  useFocus.getState().focusInput("fileFilter");
}

/** ⌘⇧F: shows code search and focuses it. */
export function searchCode(): void {
  openView({ kind: "search" });
  useFocus.getState().focusInput("codeSearch");
}

/** Restores the active tab's default layout. */
export function resetLayout(): void {
  const tabs = useTabs.getState();
  const tab = tabs.tabs.find((t) => t.id === tabs.activeTabId);
  if (tab?.kind !== "project") return;
  withDock(tab.id, (api) => applyProjectLayout(api, tabs.activeAgent[tab.id] ?? null));
}

/** Focus mode for the panel in front of the dock on screen: the dock filled with it, or back. */
export function toggleActiveFocusMode(): void {
  const panel = activeDock()?.api.activePanel;
  if (panel) toggleFocusMode(panel.api);
}

/** Whether the dock on screen is in focus mode; undefined without a panel to focus. */
export function activeFocusMode(): boolean | undefined {
  const api = activeDock()?.api;
  return api?.activePanel ? api.hasMaximizedGroup() : undefined;
}

/** Moves a panel of the dock on screen into a top-level tab of its own. */
export function detachDockPanel(panelId: string): void {
  const taken = takeDockPanel(panelId);
  if (taken) useTabs.getState().detach(taken.projectId, taken.panel, taken.title);
}

/** A panel moving out of its dock: what it shows, kept open, its tab's title and its project. */
export interface TakenPanel {
  projectId: ProjectId;
  panel: PanelParams;
  title: string;
}

/** Closes a panel of the dock on screen, for it to open elsewhere, if `accepts` its params. */
export function takeDockPanel(panelId: string, accepts: (params: PanelParams) => boolean = () => true): TakenPanel | null {
  const dock = activeDock();
  const panel = dock?.api.getPanel(panelId);
  const params = panel ? paramsOf(panel) : null;
  const projectId = dock ? tabProject(dock.tabId) : null;
  if (!panel || !params || !projectId || !accepts(params)) return null;
  const title = panel.api.title ?? panelTitle(params);
  panel.api.close();
  return { projectId, panel: { ...params, preview: false }, title };
}

/** Opens a dragged tree item as a top-level tab of its own. */
export function detachSpec(spec: PanelSpec): void {
  const agentId = spec.kind === "agent" ? spec.agentId : null;
  const agent = agentId ? useAgents.getState().agents[agentId] : undefined;
  const projectId = agent?.info.projectId ?? activeProject();
  if (!projectId) return;
  const params: PanelParams = { ...spec, preview: false };
  useTabs.getState().detach(projectId, params, panelTitle(spec, agent?.info.title));
}

/** The thread of the agent focused in the active tab. */
export function activeThreadId(): AgentId | null {
  const { activeTabId, activeAgent } = useTabs.getState();
  const agentId = activeTabId ? activeAgent[activeTabId] : undefined;
  return agentId ? (useAgents.getState().agents[agentId]?.info.rootId ?? null) : null;
}

function activeProject(): ProjectId | null {
  const { activeTabId } = useTabs.getState();
  return activeTabId ? tabProject(activeTabId) : null;
}

function tabProject(tabId: string): ProjectId | null {
  return projectOf(useTabs.getState().tabs.find((t) => t.id === tabId));
}

/** Whether the dock on screen shows the agent. */
function onScreen(agentId: AgentId): boolean {
  const dock = activeDock();
  return dock !== null && tabHasPanel(dock.tabId, (p) => p.kind === "agent" && p.agentId === agentId);
}

/** The current tab if it shows the agent or is the agent's project tab; else any other tab that shows it. */
function tabShowing(agentId: AgentId): string | null {
  const shows = (p: PanelParams) => p.kind === "agent" && p.agentId === agentId;
  const dock = activeDock();
  const projectId = useAgents.getState().agents[agentId]?.info.projectId;
  const tabs = useTabs.getState().tabs;
  // 1. The current tab already shows it.
  if (dock && tabHasPanel(dock.tabId, shows)) return dock.tabId;
  // 2. Another tab shows it (e.g. a thread moved into its own tab): switch there.
  const elsewhere = tabs.find((t) => t.id !== dock?.tabId && tabHasPanel(t.id, shows));
  if (elsewhere) return elsewhere.id;
  // 3. The current tab is the agent's project tab: open it here.
  const current = tabs.find((t) => t.id === dock?.tabId);
  return current?.kind === "project" && current.projectId === projectId ? current.id : null;
}

/** Whether a tab's dock has a matching panel: live when it's mounted, else in its saved layout. */
function tabHasPanel(tabId: string, test: (params: PanelParams) => boolean): boolean {
  const dock = mountedDocks().get(tabId);
  if (!dock) return layoutHasPanel(tabId, test);
  return dock.panels.some((panel) => {
    const params = paramsOf(panel);
    return params !== null && test(params);
  });
}
