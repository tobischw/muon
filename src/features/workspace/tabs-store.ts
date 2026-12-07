// Top-level tabs: one per open project, detached workspaces holding a single panel, Settings and Extensions.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import { notePanel } from "@/features/multiplayer/presence-store";
import { mainWindowStorage } from "@/features/popout/window-mode";
import type { AgentId, ProjectId } from "@/lib/protocol";
import { removeLayout } from "./layout-storage";
import type { PanelParams, PanelSpec } from "./panels";
import { pinnedFirst } from "./pinned-tabs";

export type TopTab = (
  | { id: string; kind: "project"; projectId: ProjectId }
  | { id: string; kind: "detached"; projectId: ProjectId; panel: PanelParams; title: string }
  | { id: typeof SETTINGS_TAB_ID; kind: "settings" }
  | { id: typeof EXTENSIONS_TAB_ID; kind: "extensions" }
) & {
  /** Pinned tabs lead the strip and have no close button. */
  pinned?: boolean;
};

export const SETTINGS_TAB_ID = "settings";
export const EXTENSIONS_TAB_ID = "extensions";

/** Tabs that belong to no project. */
export type GlobalTab = Extract<TopTab, { kind: "settings" | "extensions" }>;

interface TabsStore {
  tabs: TopTab[];
  activeTabId: string | null;
  /** The agent last focused in each tab: what "the selected agent" means there. */
  activeAgent: Record<string, AgentId>;
  /** The file last focused in each tab, revealed in the file tree. */
  activePath: Record<string, string>;

  openProject: (projectId: ProjectId) => string;
  /** Opens (or focuses) the Settings tab. Settings are global, so it belongs to no project. */
  openSettings: () => void;
  /** Opens (or focuses) the Extensions tab, which is global like Settings. */
  openExtensions: () => void;
  /** Moves a panel into a new top-level tab of its own. */
  detach: (projectId: ProjectId, panel: PanelParams, title: string) => string;
  close: (id: string) => void;
  /** Moves a tab within its section: pinned tabs stay ahead of the rest. */
  move: (id: string, toIndex: number) => void;
  setPinned: (id: string, pinned: boolean) => void;
  activate: (id: string) => void;
  /** Shows the start screen; open tabs stay in the strip. */
  showStart: () => void;
  /** Drops tabs of projects that no longer exist and opens one if none are open. */
  reconcile: (known: ProjectId[]) => void;
  setActiveAgent: (tabId: string, agentId: AgentId) => void;
  /** Forgets a tab's selected agent, e.g. once it's deleted. */
  clearActiveAgent: (tabId: string) => void;
  setActivePath: (tabId: string, path: string) => void;
}

export const projectTabId = (projectId: ProjectId) => `project:${projectId}`;

export const useTabs = create<TabsStore>()(
  persist(
    (set, get) => ({
      tabs: [],
      activeTabId: null,
      activeAgent: {},
      activePath: {},

      openProject: (projectId) => {
        const id = projectTabId(projectId);
        set((s) => ({
          tabs: s.tabs.some((t) => t.id === id) ? s.tabs : [...s.tabs, { id, kind: "project", projectId }],
          activeTabId: id,
        }));
        return id;
      },
      openSettings: () => set((s) => openGlobal(s.tabs, { id: SETTINGS_TAB_ID, kind: "settings" })),
      openExtensions: () => set((s) => openGlobal(s.tabs, { id: EXTENSIONS_TAB_ID, kind: "extensions" })),
      detach: (projectId, panel, title) => {
        const id = `detached:${crypto.randomUUID()}`;
        set((s) => ({ tabs: [...s.tabs, { id, kind: "detached", projectId, panel, title }], activeTabId: id }));
        return id;
      },
      close: (id) => {
        removeLayout(id);
        set((s) => {
          const index = s.tabs.findIndex((t) => t.id === id);
          const tabs = s.tabs.filter((t) => t.id !== id);
          const activeTabId = s.activeTabId === id ? (tabs[Math.min(index, tabs.length - 1)]?.id ?? null) : s.activeTabId;
          return { tabs, activeTabId, activeAgent: without(s.activeAgent, id), activePath: without(s.activePath, id) };
        });
      },
      move: (id, toIndex) =>
        set((s) => {
          const tab = s.tabs.find((t) => t.id === id);
          if (!tab) return s;
          const rest = s.tabs.filter((t) => t.id !== id);
          rest.splice(Math.max(0, Math.min(toIndex, rest.length)), 0, tab);
          return { tabs: pinnedFirst(rest, isPinnedTab) };
        }),
      // Pinning appends to the pinned tabs; unpinning puts the tab first among the rest.
      setPinned: (id, pinned) =>
        set((s) => ({ tabs: pinnedFirst(s.tabs.map((t) => (t.id === id ? { ...t, pinned } : t)), isPinnedTab) })),
      activate: (id) => set({ activeTabId: id }),
      showStart: () => set({ activeTabId: null }),
      reconcile: (known) => {
        const tabs = get().tabs.filter((t) => isGlobalTab(t) || known.includes(t.projectId));
        if (tabs.length === 0 && known.length > 0) tabs.push({ id: projectTabId(known.at(-1)!), kind: "project", projectId: known.at(-1)! });
        const active = get().activeTabId;
        set({ tabs, activeTabId: active && tabs.some((t) => t.id === active) ? active : (tabs[0]?.id ?? null) });
      },
      setActiveAgent: (tabId, agentId) => set((s) => ({ activeAgent: { ...s.activeAgent, [tabId]: agentId } })),
      clearActiveAgent: (tabId) => set((s) => ({ activeAgent: without(s.activeAgent, tabId) })),
      setActivePath: (tabId, path) => set((s) => ({ activePath: { ...s.activePath, [tabId]: path } })),
    }),
    // A pop-out window holds one tab of its own (features/popout); it never saves over these.
    { name: "muon.tabs", storage: createJSONStorage(() => mainWindowStorage()) },
  ),
);

function openGlobal(tabs: TopTab[], tab: GlobalTab): Pick<TabsStore, "tabs" | "activeTabId"> {
  return { tabs: tabs.some((t) => t.id === tab.id) ? tabs : [...tabs, tab], activeTabId: tab.id };
}

export function isGlobalTab(tab: TopTab): tab is GlobalTab {
  return tab.kind === "settings" || tab.kind === "extensions";
}

export function isPinnedTab(tab: TopTab): boolean {
  return tab.pinned === true;
}

function without<T>(record: Record<string, T>, key: string): Record<string, T> {
  const { [key]: _removed, ...rest } = record;
  return rest;
}

export function useActiveTab(): TopTab | undefined {
  return useTabs((s) => s.tabs.find((t) => t.id === s.activeTabId));
}

export function useActiveProject(): ProjectId | null {
  return useTabs((s) => projectOf(s.tabs.find((t) => t.id === s.activeTabId)));
}

/**
 * Records what a tab is focused on: the agent or file a panel shows. Called on dock
 * activation and whenever something is opened, because reusing an already-active
 * preview panel for a different agent or file fires no activation event. A new-thread
 * panel has no agent yet, so focusing it deselects the previous one.
 */
export function trackFocus(tabId: string, panel: PanelParams | PanelSpec | null): void {
  if (panel?.kind === "agent") useTabs.getState().setActiveAgent(tabId, panel.agentId);
  if (panel?.kind === "newThread") useTabs.getState().clearActiveAgent(tabId);
  if (panel?.kind === "file") useTabs.getState().setActivePath(tabId, panel.path);
  notePanel(tabId, panel);
}

/** The project a tab belongs to; Settings and Extensions belong to none. */
export function projectOf(tab: TopTab | undefined): ProjectId | null {
  return tab && !isGlobalTab(tab) ? tab.projectId : null;
}

/** The agent focused in the active tab. */
export function useSelectedAgentId(): AgentId | null {
  return useTabs((s) => (s.activeTabId ? (s.activeAgent[s.activeTabId] ?? null) : null));
}

/** The file focused in the active tab. */
export function useActivePath(): string | null {
  return useTabs((s) => (s.activeTabId ? (s.activePath[s.activeTabId] ?? null) : null));
}
