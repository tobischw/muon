// Which threads are waiting on the user. Each is listed once, in "Waiting on you" above the tree,
// and leaves its place in the tree until it's answered, the way pinned threads do.
import type { AgentId, ProjectId } from "@/lib/protocol";
import { selectNeedsYou, type AgentsState, type AgentState } from "@/store/agents";

/**
 * The threads with an agent waiting on the user, the thread itself or a subagent under it, in
 * the order their agents started waiting. A waiting subagent brings its whole thread up, so its
 * context comes with it.
 */
export function threadsNeedingYou(state: AgentsState, projectId: ProjectId | null): AgentState[] {
  const seen = new Set<AgentId>();
  const threads: AgentState[] = [];
  for (const agent of selectNeedsYou(state, projectId)) {
    const thread = state.agents[agent.info.rootId] ?? agent;
    if (seen.has(thread.info.id)) continue;
    seen.add(thread.info.id);
    threads.push(thread);
  }
  return threads;
}

/** The ids of those threads, for leaving them out of the tree. */
export function threadIdsNeedingYou(state: AgentsState, projectId: ProjectId | null): AgentId[] {
  return threadsNeedingYou(state, projectId).map((t) => t.info.id);
}
