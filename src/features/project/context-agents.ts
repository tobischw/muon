// Selectors over a project's `context` agents, the ones that build its context document.
import type { ProjectId } from "@/lib/protocol";
import { isActive, type AgentsState, type AgentState } from "@/store/agents";

function contextAgents(state: AgentsState, projectId: ProjectId): AgentState[] {
  return Object.values(state.agents).filter((a) => a.info.kind === "context" && a.info.projectId === projectId);
}

/** The newest context agent that is still running, if any. */
export function selectBuildingAgent(state: AgentsState, projectId: ProjectId): AgentState | undefined {
  return newest(contextAgents(state, projectId).filter((a) => isActive(a.status)));
}

/** "Building project context" or "Updating project context" while a context agent runs, else null. */
export function selectBuildingLabel(state: AgentsState, projectId: ProjectId): string | null {
  const agent = selectBuildingAgent(state, projectId);
  if (!agent) return null;
  return agent.info.updatesContext ? "Updating project context" : "Building project context";
}

/** The newest context agent, running or not: the build the overview reports on. */
export function selectLatestContextAgent(state: AgentsState, projectId: ProjectId): AgentState | undefined {
  return newest(contextAgents(state, projectId));
}

function newest(agents: AgentState[]): AgentState | undefined {
  return agents.reduce<AgentState | undefined>((latest, a) => (!latest || a.info.createdAt > latest.info.createdAt ? a : latest), undefined);
}

/**
 * Changes whenever a context agent ends a turn or finishes, which is when the
 * engine saves the document. Used to refetch it.
 */
export function selectContextVersion(state: AgentsState, projectId: ProjectId): number {
  let version = 0;
  for (const agent of contextAgents(state, projectId)) {
    for (const item of agent.transcript) {
      if (item.kind === "turnEnd" || item.kind === "outcome") version++;
    }
  }
  return version;
}

/** Top-level threads (not context agents) and how many agents of the project are running. */
export function selectProjectCounts(state: AgentsState, projectId: ProjectId): { threads: number; running: number } {
  let threads = 0;
  let running = 0;
  for (const agent of Object.values(state.agents)) {
    if (agent.info.projectId !== projectId) continue;
    if (agent.info.parentId === null && agent.info.kind !== "context") threads++;
    if (isActive(agent.status)) running++;
  }
  return { threads, running };
}
