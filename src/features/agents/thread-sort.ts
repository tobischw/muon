// Sorting for the threads sidebar: pure comparators for threads and folder trees.
import type { AgentId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import type { FolderNode, ThreadsTree } from "./folders";

export type ThreadSort = "newest" | "activity" | "status" | "name" | "oldest";

export const THREAD_SORT_OPTIONS: readonly { value: ThreadSort; label: string }[] = [
  { value: "newest", label: "Newest" },
  { value: "activity", label: "Last active" },
  { value: "status", label: "Status" },
  { value: "name", label: "Name" },
  { value: "oldest", label: "Oldest" },
];

/** Latest timestamp of activity in a thread or any of its descendants. */
export function lastActivityAt(thread: AgentState, agents: Record<AgentId, AgentState>): number {
  let latest = 0;
  const seen = new Set<AgentId>();
  const visit = (agent: AgentState) => {
    if (seen.has(agent.info.id)) return;
    seen.add(agent.info.id);
    const lastItem = agent.transcript.at(-1)?.at ?? 0;
    const candidate = Math.max(
      agent.info.createdAt,
      agent.startedAt,
      agent.activeSince ?? 0,
      agent.endedAt ?? 0,
      lastItem,
    );
    if (candidate > latest) latest = candidate;
    for (const childId of agent.children) {
      const child = agents[childId];
      if (child) visit(child);
    }
  };
  visit(thread);
  return latest;
}

/**
 * Priority rank for sorting by status (lower comes first):
 * waiting (0) -> working/thinking (1) -> idle/done (2) -> failed (3) -> cancelled (4).
 * Checks the thread and its descendants so a waiting or running subagent surfaces its thread.
 */
export function threadStatusRank(thread: AgentState, agents: Record<AgentId, AgentState>): number {
  let best = statusRank(thread.status);
  const seen = new Set<AgentId>();
  const visit = (agent: AgentState) => {
    if (seen.has(agent.info.id)) return;
    seen.add(agent.info.id);
    const rank = statusRank(agent.status);
    if (rank < best) best = rank;
    for (const childId of agent.children) {
      const child = agents[childId];
      if (child) visit(child);
    }
  };
  visit(thread);
  return best;
}

function statusRank(status: AgentState["status"]): number {
  switch (status) {
    case "waiting":
      return 0;
    case "working":
    case "thinking":
      return 1;
    case "idle":
    case "done":
      return 2;
    case "failed":
    case "interrupted":
      return 3;
    case "cancelled":
      return 4;
  }
}

export function sortThreads(
  threads: readonly AgentState[],
  sort: ThreadSort,
  agents: Record<AgentId, AgentState>,
  options: { done?: boolean } = {},
): AgentState[] {
  const list = [...threads];
  switch (sort) {
    case "newest":
      return options.done
        ? list.sort((a, b) => (b.archivedAt ?? 0) - (a.archivedAt ?? 0) || b.info.createdAt - a.info.createdAt)
        : list.sort((a, b) => b.info.createdAt - a.info.createdAt);
    case "oldest":
      return list.sort((a, b) => a.info.createdAt - b.info.createdAt);
    case "activity":
      return list.sort(
        (a, b) => lastActivityAt(b, agents) - lastActivityAt(a, agents) || b.info.createdAt - a.info.createdAt,
      );
    case "status":
      return list.sort(
        (a, b) =>
          threadStatusRank(a, agents) - threadStatusRank(b, agents) ||
          lastActivityAt(b, agents) - lastActivityAt(a, agents) ||
          b.info.createdAt - a.info.createdAt,
      );
    case "name":
      return list.sort(
        (a, b) =>
          a.info.title.localeCompare(b.info.title, undefined, { sensitivity: "base" }) ||
          b.info.createdAt - a.info.createdAt,
      );
  }
}

/**
 * Sorts threads inside every folder and at the top level.
 * Sibling folders keep their manual drag order for `newest`/`oldest`, and sort
 * by name, latest activity, or strongest status for the other modes.
 */
export function sortThreadsTree(
  tree: ThreadsTree,
  sort: ThreadSort,
  agents: Record<AgentId, AgentState>,
): ThreadsTree {
  const sortNodes = (nodes: readonly FolderNode[]): FolderNode[] => {
    const mapped = nodes.map((node) => ({
      ...node,
      folders: sortNodes(node.folders),
      threads: sortThreads(node.threads, sort, agents),
    }));
    switch (sort) {
      case "newest":
      case "oldest":
        return mapped;
      case "name":
        return mapped.sort(
          (a, b) =>
            a.folder.name.localeCompare(b.folder.name, undefined, { sensitivity: "base" }) ||
            a.folder.order - b.folder.order,
        );
      case "activity":
        return mapped.sort((a, b) => {
          const aTime = folderLastActivity(a, agents);
          const bTime = folderLastActivity(b, agents);
          if (aTime !== bTime) return bTime - aTime;
          return a.folder.order - b.folder.order;
        });
      case "status":
        return mapped.sort((a, b) => {
          const aRank = folderStatusRank(a, agents);
          const bRank = folderStatusRank(b, agents);
          if (aRank !== bRank) return aRank - bRank;
          return a.folder.order - b.folder.order;
        });
    }
  };
  return {
    folders: sortNodes(tree.folders),
    threads: sortThreads(tree.threads, sort, agents),
  };
}

function folderLastActivity(node: FolderNode, agents: Record<AgentId, AgentState>): number {
  let latest = -1;
  for (const thread of node.threads) {
    latest = Math.max(latest, lastActivityAt(thread, agents));
  }
  for (const child of node.folders) {
    latest = Math.max(latest, folderLastActivity(child, agents));
  }
  return latest;
}

function folderStatusRank(node: FolderNode, agents: Record<AgentId, AgentState>): number {
  let best = 99;
  for (const thread of node.threads) {
    best = Math.min(best, threadStatusRank(thread, agents));
  }
  for (const child of node.folders) {
    best = Math.min(best, folderStatusRank(child, agents));
  }
  return best;
}
