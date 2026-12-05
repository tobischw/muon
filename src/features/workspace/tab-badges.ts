// What a project tab's badges count. Pure.
import type { ProjectId } from "@/lib/protocol";
import { isActive, isDone, type AgentsState } from "@/store/agents";

/** How long a thread counts as "just finished" on its project's tab. */
export const JUST_FINISHED_MS = 10 * 60_000;

/**
 * Threads in the project whose turn ended within the last few minutes and that aren't running
 * again, failed, or already in Done. Subagents roll up into their thread.
 */
export function justFinished(state: AgentsState, projectId: ProjectId, now: number): number {
  return Object.values(state.agents).filter(
    (a) =>
      a.info.projectId === projectId &&
      a.info.kind !== "subagent" &&
      a.info.kind !== "context" &&
      !isActive(a.status) &&
      a.status !== "failed" &&
      !isDone(state, a) &&
      a.endedAt !== null &&
      now - a.endedAt < JUST_FINISHED_MS,
  ).length;
}
