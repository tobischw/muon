// The processes panel's view of a scope's processes: search, status and agent filters, and the
// split into running ones (always shown) and finished ones (a group that starts collapsed).
import { matchesQuery, NO_MATCHES } from "@/components/search/search";
import type { AgentId, ProcessInfo } from "@/lib/protocol";
import { isRunning, processState } from "./processes";

export type StatusFilter = "all" | "running" | "finished" | "failed";

export const STATUS_FILTER_LABEL: Record<StatusFilter, string> = {
  all: "All",
  running: "Running",
  finished: "Finished",
  failed: "Failed",
};

export interface ProcessFilter {
  query: string;
  status: StatusFilter;
  /** Only this agent's processes; `null` for every agent. */
  agentId: AgentId | null;
}

export const NO_FILTER: ProcessFilter = { query: "", status: "all", agentId: null };

/** An agent's title by id, for matching a query against who ran a process. */
export type TitleOf = (agentId: AgentId) => string | undefined;

/** What a query is matched against: the command, the agent's and its thread's titles, and the ports. */
export function searchText(process: ProcessInfo, titleOf: TitleOf): string {
  return [process.command, titleOf(process.agentId), titleOf(process.threadId), ...process.ports.map((port) => `:${port}`)]
    .filter(Boolean)
    .join("\n");
}

export function matchesStatus(process: ProcessInfo, status: StatusFilter): boolean {
  switch (status) {
    case "all":
      return true;
    case "running":
      return isRunning(process);
    case "finished":
      return !isRunning(process);
    case "failed":
      return processState(process.status) === "failed";
  }
}

export interface ProcessGroups {
  /** Newest start first. */
  running: ProcessInfo[];
  /** Most recently ended first. */
  finished: ProcessInfo[];
  /** Per status choice, how many processes it would show with the query and agent as they are. */
  counts: Record<StatusFilter, number>;
}

/** Filters a scope's processes and splits them into running and finished, each in display order. */
export function groupProcesses(processes: readonly ProcessInfo[], filter: ProcessFilter, titleOf: TitleOf): ProcessGroups {
  const candidates = processes.filter(
    (p) => (filter.agentId === null || p.agentId === filter.agentId) && matchesQuery(searchText(p, titleOf), filter.query),
  );
  const counts = Object.fromEntries(
    (Object.keys(STATUS_FILTER_LABEL) as StatusFilter[]).map((status) => [status, candidates.filter((p) => matchesStatus(p, status)).length]),
  ) as Record<StatusFilter, number>;
  const shown = candidates.filter((p) => matchesStatus(p, filter.status));
  return {
    running: shown.filter(isRunning).sort((a, b) => b.startedAt - a.startedAt),
    finished: shown.filter((p) => !isRunning(p)).sort((a, b) => endedAt(b) - endedAt(a)),
    counts,
  };
}

function endedAt(process: ProcessInfo): number {
  return process.endedAt ?? process.startedAt;
}

/** The finished group opens by itself while it would otherwise hide what the user asked for. */
export function finishedForcedOpen(filter: ProcessFilter): boolean {
  return filter.query.trim() !== "" || filter.status === "finished" || filter.status === "failed";
}

/** A filter other than the query is narrowing the list. */
export function isNarrowed(filter: ProcessFilter): boolean {
  return filter.status !== "all" || filter.agentId !== null;
}

/** The agents that ran any of `processes`, most recently active first, for the agent filter. */
export function processAgents(processes: readonly ProcessInfo[]): AgentId[] {
  return [...new Set([...processes].sort((a, b) => b.startedAt - a.startedAt).map((p) => p.agentId))];
}

/** How many processes the search shows, for the search field; null while there's no query. */
export function searchCount(groups: ProcessGroups, filter: ProcessFilter): number | null {
  return filter.query.trim() === "" ? null : groups.running.length + groups.finished.length;
}

/**
 * The quiet line where rows would be: no processes at all, none passing the filter menu, or nothing
 * running above the finished ones. A search that matches nothing says so in the field instead.
 */
export function listNotice(total: number, groups: ProcessGroups, filter: ProcessFilter): string | null {
  if (total === 0) return "No processes yet";
  const searching = filter.query.trim() !== "";
  if (groups.running.length > 0) return null;
  if (groups.finished.length === 0) return searching ? null : filter.status === "running" ? "Nothing running" : NO_MATCHES;
  return !searching && filter.status === "all" ? "Nothing running" : null;
}
