// Which threads are waiting on the user. Each is listed once, in "Waiting on you" above the tree,
// and leaves its place in the tree until it's answered, the way pinned threads do. In a shared
// project that's only what's theirs to answer (multiplayer/for-you.ts); the rest stays in the tree.
import type { AgentId, ProjectId } from "@/lib/protocol";
import { waitsOnYou, type Viewer } from "@/features/multiplayer/for-you";
import { selectNeedsYou, type AgentsState, type AgentState } from "@/store/agents";

/** The agents waiting on you in a project, outside Done; `viewer` is who you are there. */
export function agentsWaitingOnYou(state: AgentsState, projectId: ProjectId | null, viewer: Viewer | null): AgentState[] {
  return selectNeedsYou(state, projectId).filter((agent) => waitsOnYou(viewer, agent, state.agents[agent.info.rootId] ?? agent));
}

/**
 * The threads with an agent waiting on you, the thread itself or a subagent under it, in the
 * order their agents started waiting. A waiting subagent brings its whole thread up, so its
 * context comes with it.
 */
export function threadsNeedingYou(state: AgentsState, projectId: ProjectId | null, viewer: Viewer | null): AgentState[] {
  const seen = new Set<AgentId>();
  const threads: AgentState[] = [];
  for (const agent of agentsWaitingOnYou(state, projectId, viewer)) {
    const thread = state.agents[agent.info.rootId] ?? agent;
    if (seen.has(thread.info.id)) continue;
    seen.add(thread.info.id);
    threads.push(thread);
  }
  return threads;
}

/** The ids of those threads, for leaving them out of the tree. */
export function threadIdsNeedingYou(state: AgentsState, projectId: ProjectId | null, viewer: Viewer | null): AgentId[] {
  return threadsNeedingYou(state, projectId, viewer).map((t) => t.info.id);
}

/** The threads waiting on you in every project, sorted, for the Dock; `viewerIn` says who you are in each. */
export function threadIdsWaitingOnYou(state: AgentsState, viewerIn: (projectId: ProjectId) => Viewer | null): AgentId[] {
  const projects = new Set(Object.values(state.agents).map((agent) => agent.info.projectId));
  return [...projects].flatMap((projectId) => threadIdsNeedingYou(state, projectId, viewerIn(projectId))).sort();
}
