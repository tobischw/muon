import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useSelectedAgentId } from "./tabs-store";

/** The thread of the agent focused in the active tab; panels without a fixed thread follow it. */
export function useActiveThreadId(): AgentId | null {
  const agentId = useSelectedAgentId();
  return useAgents((s) => (agentId ? (s.agents[agentId]?.info.rootId ?? null) : null));
}

/** A panel's own thread if it has one, else the active thread. */
export function useThreadFor(fixed: AgentId | undefined): AgentId | null {
  const active = useActiveThreadId();
  return fixed ?? active;
}
