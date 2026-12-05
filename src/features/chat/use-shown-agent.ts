import { useCallback, useContext, useSyncExternalStore } from "react";
import type { AgentId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { DockShownContext } from "@/features/workspace/dock-shown";

/**
 * The agent, following its updates only while its dock is on screen. A transcript in a hidden
 * tab would otherwise re-render on every frame its agent streams, for no one to see.
 */
export function useShownAgent(agentId: AgentId): AgentState | undefined {
  const shown = useContext(DockShownContext);
  const subscribe = useCallback((onChange: () => void) => (shown ? useAgents.subscribe(onChange) : () => {}), [shown]);
  return useSyncExternalStore(subscribe, () => useAgents.getState().agents[agentId]);
}
