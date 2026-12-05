// Live threads first: inside each folder and at the top level, threads at work or waiting on
// the user go above the rest, whatever the chosen sort. Pure; the caller passes the time.
import type { AgentId, ThreadFolder } from "@/lib/protocol";
import { isActive, type AgentState } from "@/store/agents";
import { buildFolderTree, type FolderNode, type ThreadsTree } from "./folders";
import { sortThreads, sortThreadsTree, type ThreadSort } from "./thread-sort";

/** How long a thread that just stopped stays among the live ones, so it doesn't jump away while being read. */
export const LIVE_GRACE_MS = 10_000;

/** Whether the thread or an agent under it is thinking, working, waiting on the user, or holding queued messages. */
export function isThreadBusy(thread: AgentState, agents: Record<AgentId, AgentState>): boolean {
  return someInThread(thread, agents, (a) => isActive(a.status) || a.queued.length > 0);
}

/**
 * Busy, or stopped less than `LIVE_GRACE_MS` ago. Thinking and working are both busy, so flipping
 * between them never moves a thread; only crossing the busy/idle boundary (plus the grace) does.
 */
export function isThreadLive(thread: AgentState, agents: Record<AgentId, AgentState>, now: number): boolean {
  if (isThreadBusy(thread, agents)) return true;
  const ended = lastEndedAt(thread, agents);
  return ended !== null && now - ended < LIVE_GRACE_MS;
}

/**
 * Live threads first, then the rest, each part in the order given (the chosen sort). Under
 * "Last active", live threads order by when their turn started instead: their latest activity
 * changes with every event, so they would otherwise keep swapping places.
 */
export function liveFirst(
  threads: readonly AgentState[],
  agents: Record<AgentId, AgentState>,
  now: number,
  sort: ThreadSort,
): AgentState[] {
  const live: AgentState[] = [];
  const rest: AgentState[] = [];
  for (const thread of threads) (isThreadLive(thread, agents, now) ? live : rest).push(thread);
  if (sort === "activity") {
    live.sort((a, b) => turnStartedAt(b) - turnStartedAt(a) || b.info.createdAt - a.info.createdAt);
  }
  return [...live, ...rest];
}

/** `liveFirst` inside every folder and at the top level; folders keep their order. */
export function liveFirstTree(
  tree: ThreadsTree,
  agents: Record<AgentId, AgentState>,
  now: number,
  sort: ThreadSort,
): ThreadsTree {
  const visit = (node: FolderNode): FolderNode => ({
    ...node,
    folders: node.folders.map(visit),
    threads: liveFirst(node.threads, agents, now, sort),
  });
  return { folders: tree.folders.map(visit), threads: liveFirst(tree.threads, agents, now, sort) };
}

/**
 * The sidebar's order: pinned threads on top in the chosen sort, keeping their place; then the
 * folder tree of the rest, sorted, with live threads first in each folder and at the top level.
 */
export function arrangeThreads(
  threads: readonly AgentState[],
  folders: readonly ThreadFolder[],
  sort: ThreadSort,
  agents: Record<AgentId, AgentState>,
  now: number,
): { pinned: AgentState[]; tree: ThreadsTree } {
  const pinned = sortThreads(threads.filter((t) => t.pinned), sort, agents);
  const tree = sortThreadsTree(buildFolderTree(folders, threads.filter((t) => !t.pinned)), sort, agents);
  return { pinned, tree: liveFirstTree(tree, agents, now, sort) };
}

/** When the next of `threads` leaves its grace period, so the order can be redone then; null if none is in it. */
export function nextGraceEnd(
  threads: readonly AgentState[],
  agents: Record<AgentId, AgentState>,
  now: number,
): number | null {
  let next: number | null = null;
  for (const thread of threads) {
    if (isThreadBusy(thread, agents)) continue;
    const ended = lastEndedAt(thread, agents);
    if (ended === null) continue;
    const end = ended + LIVE_GRACE_MS;
    if (end > now && (next === null || end < next)) next = end;
  }
  return next;
}

/** When the thread or an agent under it last stopped being active; null if none ever ran. */
function lastEndedAt(thread: AgentState, agents: Record<AgentId, AgentState>): number | null {
  let latest: number | null = null;
  someInThread(thread, agents, (a) => {
    if (a.endedAt !== null && (latest === null || a.endedAt > latest)) latest = a.endedAt;
    return false;
  });
  return latest;
}

/** When the thread's latest message from the user arrived, else when it was created. Fixed while a turn runs. */
function turnStartedAt(thread: AgentState): number {
  for (let i = thread.transcript.length - 1; i >= 0; i--) {
    const item = thread.transcript[i];
    if (item.kind === "user") return item.at;
  }
  return thread.info.createdAt;
}

/** Whether the thread or any agent under it passes `test`; visits each agent once. */
function someInThread(
  thread: AgentState,
  agents: Record<AgentId, AgentState>,
  test: (agent: AgentState) => boolean,
): boolean {
  const seen = new Set<AgentId>();
  const visit = (agent: AgentState): boolean => {
    if (seen.has(agent.info.id)) return false;
    seen.add(agent.info.id);
    if (test(agent)) return true;
    return agent.children.some((id) => {
      const child = agents[id];
      return child !== undefined && visit(child);
    });
  };
  return visit(thread);
}
