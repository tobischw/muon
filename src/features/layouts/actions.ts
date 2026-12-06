// Applying a layout to a project tab, taking it back, and passing on an offer.
import { toast } from "sonner";
import type { AgentId, LayoutSpec, ProjectId } from "@/lib/protocol";
import { useExtensions } from "@/features/extensions/store";
import { isGone } from "@/features/workspace/close-deleted";
import { mountedDocks, withDock } from "@/features/workspace/dock-registry";
import { forgetLayoutBefore, loadLayoutBefore, saveLayoutBefore } from "@/features/workspace/layout-storage";
import { PANEL_COMPONENTS } from "@/features/workspace/panels/registry";
import { activityBarOn } from "@/features/workspace/sidebar/setting";
import { useTabs } from "@/features/workspace/tabs-store";
import { useAgents } from "@/store/agents-store";
import { applyLayout, restoreLayout } from "./apply";
import { useHandledLayouts } from "./handled-store";
import type { LayoutOffer } from "./offer";
import { resolveLayout, type LayoutContext } from "./resolve";

/**
 * Lays out the tab's dock by `spec`, keeping its layout so far for Undo layout. With `offerKey`,
 * the offer it came from counts as handled in the project and isn't offered again.
 */
export function applyLayoutSpec(tabId: string, spec: LayoutSpec, title: string, offerKey?: string): void {
  const projectId = projectOfTab(tabId);
  if (!projectId) return;
  withDock(tabId, (api) => {
    saveLayoutBefore(tabId, api.toJSON());
    const agents = useAgents.getState().agents;
    applyLayout(api, resolveLayout(spec, layoutContext(tabId, projectId)), {
      activityBar: activityBarOn(),
      titleOf: (panel) => (panel.kind === "agent" ? agents[panel.agentId]?.info.title : undefined),
    });
    if (offerKey) useHandledLayouts.getState().handle(projectId, offerKey);
    toast("Layout applied", { id: `layout:${tabId}`, description: title, action: { label: "Undo", onClick: () => undoLayout(tabId) } });
  });
}

export function applyOffer(tabId: string, offer: LayoutOffer): void {
  applyLayoutSpec(tabId, offer.spec, offer.title, offer.key);
}

/** "Not now": the offer doesn't come back in this project. */
export function passOnOffer(tabId: string, offer: LayoutOffer): void {
  const projectId = projectOfTab(tabId);
  if (projectId) useHandledLayouts.getState().handle(projectId, offer.key);
}

/** Whether the tab has a layout from before a profile to go back to. */
export function canUndoLayout(tabId: string): boolean {
  return loadLayoutBefore(tabId) !== null;
}

/** Puts back the layout the tab had before the last profile was applied. */
export function undoLayout(tabId: string): void {
  const saved = loadLayoutBefore(tabId);
  const api = mountedDocks().get(tabId);
  if (!saved || !api) return;
  try {
    restoreLayout(api, saved, (component, params) => Object.hasOwn(PANEL_COMPONENTS, component) && !isGone(params));
    forgetLayoutBefore(tabId);
  } catch {
    toast.error("Couldn't restore the previous layout");
  }
}

function projectOfTab(tabId: string): ProjectId | null {
  const tab = useTabs.getState().tabs.find((t) => t.id === tabId);
  return tab?.kind === "project" ? tab.projectId : null;
}

/** What a layout resolves against in this tab: its threads, its dock's kinds, a running server. */
function layoutContext(tabId: string, projectId: ProjectId): LayoutContext {
  const { agents, processes } = useAgents.getState();
  const selected = useTabs.getState().activeAgent[tabId];
  const focused = selected ? (agents[selected]?.info.rootId ?? null) : null;
  const recent = (id: AgentId) => {
    const agent = agents[id];
    return agent.activeSince ?? agent.endedAt ?? agent.startedAt;
  };
  const others = Object.values(agents)
    .filter((a) => a.info.projectId === projectId && a.info.id !== focused && !a.archived && (a.info.kind === "thread" || a.info.kind === "fork"))
    .map((a) => a.info.id)
    .sort((a, b) => recent(b) - recent(a));
  const server = Object.values(processes).find((p) => focused !== null && p.threadId === focused && p.status.state === "running" && p.ports.length > 0);
  return {
    focused,
    others,
    known: (kind) => Object.hasOwn(PANEL_COMPONENTS, kind),
    extensionPanels: useExtensions.getState().contributions?.panels ?? [],
    serverUrl: server ? `http://localhost:${server.ports[0]}` : null,
  };
}
