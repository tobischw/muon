// A pinned thread is a pinned tab too, and the other way round. The thread's pin (saved by the
// engine) leads: pinning one opens its tab pinned, unpinning one unpins its tabs everywhere, and
// pinning or unpinning a thread's tab pins or unpins the thread (see panel-tab-menu).
import type { DockviewApi } from "dockview-react";
import type { AgentId } from "@/lib/protocol";
import type { AgentsState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { mountedDocks, withDock } from "./dock-registry";
import { openAgent } from "./open";
import { setTabPinned } from "./pinned-tabs";
import { paramsOf } from "./placement";
import { useTabs } from "./tabs-store";

/** The pinned threads and forks. Pure. */
export function pinnedThreads(state: AgentsState): Set<AgentId> {
  return new Set(Object.values(state.agents).flatMap((a) => (a.pinned && a.info.kind !== "subagent" ? [a.info.id] : [])));
}

/** Which threads were pinned and unpinned between two sets. Pure. */
export function pinChanges(before: ReadonlySet<AgentId>, after: ReadonlySet<AgentId>): { pinned: AgentId[]; unpinned: AgentId[] } {
  return {
    pinned: [...after].filter((id) => !before.has(id)),
    unpinned: [...before].filter((id) => !after.has(id)),
  };
}

/** Pins or unpins the tabs that show `agentId` in one dock. */
function setAgentTabsPinned(api: DockviewApi, agentId: AgentId, pinned: boolean): void {
  for (const panel of api.panels) {
    const params = paramsOf(panel);
    if (params?.kind === "agent" && params.agentId === agentId && (params.pinned === true) !== pinned) {
      setTabPinned(panel.api, params, pinned);
    }
  }
}

/**
 * Follows thread pins from now on: a newly pinned thread opens as a pinned tab, a newly unpinned
 * one's tabs are unpinned (and stay open). Pins that exist at start are left as the layout has them.
 */
export function followThreadPins(): () => void {
  let before = pinnedThreads(useAgents.getState());
  let seen = useAgents.getState().agents;
  return useAgents.subscribe((state) => {
    // Most store changes are streamed output: the agents themselves didn't change.
    if (state.agents === seen) return;
    seen = state.agents;
    const after = pinnedThreads(state);
    const { pinned, unpinned } = pinChanges(before, after);
    before = after;
    for (const id of unpinned) mountedDocks().forEach((api) => setAgentTabsPinned(api, id, false));
    for (const id of pinned) {
      openAgent(id, { keep: true });
      // openAgent made its tab the active one; its dock may mount only now.
      const tabId = useTabs.getState().activeTabId;
      if (tabId) withDock(tabId, (api) => setAgentTabsPinned(api, id, true));
    }
  });
}
