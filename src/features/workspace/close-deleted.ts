// Tabs and panels that belong to an agent close when its thread is deleted or moved to Done,
// wherever they are: mounted docks, moved-out top tabs, and other tabs' saved layouts.
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { mountedDocks } from "./dock-registry";
import { loadLayout, saveLayout } from "./layout-storage";
import { isPanelParams } from "./panels";
import { sanitizeLayout } from "./sanitize-layout";
import { useTabs } from "./tabs-store";

/** The agent a panel shows or works in (agent, file, diff, artifact and terminal panels), if any. */
function agentOf(params: unknown): AgentId | null {
  return isPanelParams(params) && "agentId" in params ? (params.agentId ?? null) : null;
}

/**
 * Whether saved panel params point at an agent that no longer exists. Unknown until the
 * agents are loaded, so nothing is dropped before then.
 */
export function isGone(params: unknown): boolean {
  const agentId = agentOf(params);
  const { agents, lastSeq } = useAgents.getState();
  return agentId !== null && lastSeq > 0 && !(agentId in agents);
}

/**
 * Closes everything showing agents whose thread was deleted or just moved to Done. Opening a
 * Done thread afterwards works as usual: only the move itself closes tabs. Returns the unsubscribe function.
 */
export function followDeletedAgents(): () => void {
  return useAgents.subscribe((state, previous) => {
    if (state.agents === previous.agents) return;
    const gone = new Set(Object.keys(previous.agents).filter((id) => !(id in state.agents)));
    const archivedThreads = new Set(
      Object.values(state.agents)
        .filter((a) => a.archived && previous.agents[a.info.id] && !previous.agents[a.info.id].archived)
        .map((a) => a.info.id),
    );
    for (const agent of Object.values(state.agents)) {
      if (archivedThreads.has(agent.info.rootId)) gone.add(agent.info.id);
    }
    if (gone.size > 0) closeAgents(gone);
  });
}

function closeAgents(removed: ReadonlySet<AgentId>) {
  const showsRemoved = (params: unknown) => {
    const agentId = agentOf(params);
    return agentId !== null && removed.has(agentId);
  };
  closePanelsWhere(showsRemoved);
  for (const [tabId, agentId] of Object.entries(useTabs.getState().activeAgent)) {
    if (removed.has(agentId)) useTabs.getState().clearActiveAgent(tabId);
  }
}

/** Closes every panel whose params match, wherever it is: mounted docks, moved-out top tabs and other tabs' saved layouts. */
export function closePanelsWhere(matches: (params: unknown) => boolean): void {
  const docks = mountedDocks();
  for (const dock of docks.values()) dock.panels.filter((panel) => matches(panel.params)).forEach((panel) => panel.api.close());

  const tabs = useTabs.getState();
  tabs.tabs.filter((tab) => tab.kind === "detached" && matches(tab.panel)).forEach((tab) => tabs.close(tab.id));
  // Tabs that aren't mounted keep their layout in storage; drop the panels there too.
  for (const tab of useTabs.getState().tabs) {
    if (docks.has(tab.id)) continue;
    const saved = loadLayout(tab.id);
    if (!saved) continue;
    const kept = sanitizeLayout(saved, (_, params) => !matches(params));
    if (Object.keys(kept.panels).length < Object.keys(saved.panels).length) saveLayout(tab.id, kept);
  }
}
