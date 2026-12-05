// When to offer moving finished threads to Done in one go, and what "Not now" and Undo remember.
// Pure: the caller passes the clock.
import type { AgentId, ProjectId } from "@/lib/protocol";
import { finishedTurn, isActive, type AgentState, type AgentsState } from "@/store/agents";

/** Open threads (outside Done) a project needs before the offer makes sense. */
export const CLEANUP_MIN_OPEN = 8;
/** Finished threads among them before it's offered. */
export const CLEANUP_MIN_FINISHED = 4;
/** How long a finished thread sits untouched before it counts. */
export const CLEANUP_IDLE_MS = 30 * 60_000;
/** How long "Not now" holds while the set doesn't grow. */
export const CLEANUP_SNOOZE_MS = 24 * 3_600_000;
/** What "Always" sets the automatic cleanup to, when it's off or slower. */
export const AUTO_CLEANUP_HOURS = 6;
export const AUTO_ARCHIVE_KEY = "threads.autoArchiveAfterHours";

/** "Not now" for a project: how many threads were offered, and when. */
export interface CleanupSnooze {
  count: number;
  at: number;
}

const isThread = (a: AgentState) => a.info.kind === "thread" || a.info.kind === "fork";

/**
 * Threads of a project that look finished, oldest activity first; empty unless the project has
 * at least CLEANUP_MIN_OPEN open threads and CLEANUP_MIN_FINISHED of them are finished.
 */
export function selectCleanup(state: AgentsState, projectId: ProjectId | null, now: number): AgentState[] {
  const all = Object.values(state.agents).filter((a) => a.info.projectId === projectId);
  const open = all.filter((a) => isThread(a) && a.info.rootId === a.info.id && !a.archived);
  if (open.length < CLEANUP_MIN_OPEN) return [];

  const trees = new Map<AgentId, AgentState[]>();
  for (const agent of all) {
    const tree = trees.get(agent.info.rootId);
    if (tree) tree.push(agent);
    else trees.set(agent.info.rootId, [agent]);
  }
  const finished = open
    .map((thread) => ({ thread, tree: trees.get(thread.info.id) ?? [thread] }))
    .filter(({ thread, tree }) => isFinished(thread, tree))
    .map(({ thread, tree }) => ({ thread, touched: lastTouched(tree) }))
    .filter(({ touched }) => now - touched >= CLEANUP_IDLE_MS)
    .sort((a, b) => a.touched - b.touched)
    .map(({ thread }) => thread);
  return finished.length >= CLEANUP_MIN_FINISHED ? finished : [];
}

/**
 * Its last turn ended cleanly and nothing is left to do: not pinned, nothing running, waiting on
 * the user or queued anywhere in its tree. Stopped and failed turns don't count.
 */
function isFinished(thread: AgentState, tree: AgentState[]): boolean {
  if (thread.pinned || finishedTurn(thread) === null) return false;
  if (thread.outcome && thread.outcome.kind !== "done") return false;
  return tree.every((a) => !isActive(a.status) && a.queued.length === 0 && !a.pendingPermission && !a.pendingQuestion);
}

/** When anything in a thread's tree last happened. */
function lastTouched(tree: AgentState[]): number {
  let latest = 0;
  for (const a of tree) latest = Math.max(latest, a.startedAt, a.endedAt ?? 0, a.transcript.at(-1)?.at ?? 0);
  return latest;
}

/** "Not now" holds for a day, or until more threads are finished than when it was said. */
export function isSnoozed(snooze: CleanupSnooze | undefined, count: number, now: number): boolean {
  return snooze !== undefined && count <= snooze.count && now - snooze.at < CLEANUP_SNOOZE_MS;
}

/** Automatic cleanup is on and at least as quick as "Always" would make it: the offer is moot. */
export function isAutoCleanupOn(hours: number): boolean {
  return hours > 0 && hours <= AUTO_CLEANUP_HOURS;
}

/** Of the threads a cleanup moved, the ones still in Done: what Undo reopens. */
export function threadsToReopen(state: AgentsState, moved: readonly AgentId[]): AgentId[] {
  return moved.filter((id) => state.agents[id]?.archived === true);
}

/** "1 finished thread", "7 finished threads". */
export function countThreads(n: number, adjective = ""): string {
  const noun = n === 1 ? "thread" : "threads";
  return adjective ? `${n} ${adjective} ${noun}` : `${n} ${noun}`;
}
