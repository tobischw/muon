// Applying a layout to a project tab, previewing and taking it back, passing on an offer, and
// suggesting a layout to everyone in a shared project.
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentId, LayoutSpec, ProjectId } from "@/lib/protocol";
import { useExtensions } from "@/features/extensions/store";
import { roleIn } from "@/features/multiplayer/people";
import { useRunners } from "@/features/runners/store";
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
import { maySuggestToEveryone, shareThread } from "./suggestions";

/** Long enough to reach "Suggest to everyone" after looking the new layout over. */
const SHAREABLE_TOAST_MS = 10_000;

export interface ApplyLayoutOptions {
  /** The offer it answers: it counts as handled in the project and isn't offered again. */
  offerKey?: string;
  /** Only trying it: no toast, and nothing counts as handled until it's kept. */
  preview?: boolean;
  /** Picked by the person rather than suggested in a thread: they may suggest it to everyone. */
  shareable?: boolean;
}

/** Lays out the tab's dock by `spec`, keeping its layout so far for Undo layout. */
export function applyLayoutSpec(tabId: string, spec: LayoutSpec, title: string, options: ApplyLayoutOptions = {}): void {
  const projectId = projectOfTab(tabId);
  if (!projectId) return;
  withDock(tabId, (dock) => {
    saveLayoutBefore(tabId, dock.toJSON());
    const agents = useAgents.getState().agents;
    applyLayout(dock, resolveLayout(spec, layoutContext(tabId, projectId)), {
      activityBar: activityBarOn(),
      titleOf: (panel) => (panel.kind === "agent" ? agents[panel.agentId]?.info.title : undefined),
    });
    if (options.offerKey) useHandledLayouts.getState().handle(projectId, options.offerKey);
    if (!options.preview) announceApplied(tabId, projectId, spec, title, options.shareable === true);
  });
}

/** "Layout applied", with Undo; in a shared project, for a layout of your own choosing, Suggest to everyone. */
function announceApplied(tabId: string, projectId: ProjectId, spec: LayoutSpec, title: string, shareable: boolean) {
  const { list } = useRunners.getState();
  const share = shareable && maySuggestToEveryone(roleIn(projectId, list, useAgents.getState().shared[projectId]));
  toast("Layout applied", {
    id: `layout:${tabId}`,
    description: title,
    action: { label: "Undo", onClick: () => undoLayout(tabId) },
    ...(share && {
      cancel: { label: "Suggest to everyone", onClick: () => void suggestToEveryone(tabId, projectId, spec, title) },
      duration: SHAREABLE_TOAST_MS,
    }),
  });
}

/** Records the layout in a thread of the project, so everyone in it is offered it; nobody's changes. */
async function suggestToEveryone(tabId: string, projectId: ProjectId, spec: LayoutSpec, title: string): Promise<void> {
  const thread = shareThread(useAgents.getState().agents, projectId, useTabs.getState().activeAgent[tabId] ?? null);
  if (!thread) {
    toast("Start a thread first: suggestions are kept in one");
    return;
  }
  try {
    await api.shareLayout(thread, title, spec);
    toast("Suggested to everyone", { description: title });
  } catch (err) {
    toast.error("Couldn't suggest the layout", { description: String(err) });
  }
}

export function applyOffer(tabId: string, offer: LayoutOffer): void {
  applyLayoutSpec(tabId, offer.spec, offer.title, { offerKey: offer.key, shareable: offer.source === "files" });
}

/**
 * Lays out the project tab of the thread a layout was suggested in, around that thread, or with
 * `preview` only tries it. Returns the tab, for Undo.
 */
export function applySuggestion(agentId: AgentId, offer: LayoutOffer, options: { preview?: boolean } = {}): string | null {
  const agent = useAgents.getState().agents[agentId];
  if (!agent) return null;
  const tabs = useTabs.getState();
  const tabId = tabs.openProject(agent.info.projectId);
  // The layout's "thread" is the one that suggested it; a context agent's leaves the tab's own.
  if (agent.info.kind !== "context") tabs.setActiveAgent(tabId, agent.info.rootId);
  applyLayoutSpec(tabId, offer.spec, offer.title, options.preview ? { preview: true } : { offerKey: offer.key });
  return tabId;
}

/** "Not now", or Keep after a preview: either way the offer is answered in this project. */
export function answerOffer(projectId: ProjectId, offer: LayoutOffer): void {
  useHandledLayouts.getState().handle(projectId, offer.key);
}

/** "Not now": the offer doesn't come back in this project. */
export function passOnOffer(tabId: string, offer: LayoutOffer): void {
  const projectId = projectOfTab(tabId);
  if (projectId) answerOffer(projectId, offer);
}

/** Whether the tab has a layout from before a profile to go back to. */
export function canUndoLayout(tabId: string): boolean {
  return loadLayoutBefore(tabId) !== null;
}

/** Puts back the layout the tab had before the last profile was applied. */
export function undoLayout(tabId: string): void {
  const saved = loadLayoutBefore(tabId);
  const dock = mountedDocks().get(tabId);
  if (!saved || !dock) return;
  try {
    restoreLayout(dock, saved, (component, params) => Object.hasOwn(PANEL_COMPONENTS, component) && !isGone(params));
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
    extensionPanels: useExtensions.getState().contributions?.panels ?? [],
    serverUrl: server ? `http://localhost:${server.ports[0]}` : null,
  };
}
