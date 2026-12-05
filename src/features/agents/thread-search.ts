// Direct search across threads: matches titles, folders, branches, tasks, subagents, and messages.
import type { AgentId } from "@/lib/protocol";
import type { AgentState, TranscriptItem } from "@/store/agents";
import type { FolderNode, ThreadsTree } from "./folders";

const SNIPPET_RADIUS = 36;
const MAX_SNIPPET = 90;

export interface ThreadMatch {
  thread: AgentState;
  /** Short matched text when the query hit outside the thread title; null when the title itself matches. */
  snippet: string | null;
}

/** Splits a search query into lowercase non-empty terms. */
export function queryTerms(query: string): string[] {
  return query.trim().toLowerCase().split(/\s+/).filter(Boolean);
}

/**
 * Matches threads against `query`. Every whitespace-separated term must appear
 * somewhere in the thread (title, folder path, branch, tasks, transcript, or descendants).
 */
export function searchThreads(
  threads: readonly AgentState[],
  query: string,
  agents: Record<AgentId, AgentState>,
  folderPathById?: ReadonlyMap<string, string>,
): ThreadMatch[] {
  const terms = queryTerms(query);
  if (terms.length === 0) return threads.map((thread) => ({ thread, snippet: null }));
  const matches: ThreadMatch[] = [];
  for (const thread of threads) {
    const match = matchThread(thread, terms, agents, folderPathById);
    if (match) matches.push(match);
  }
  return matches;
}

function matchThread(
  thread: AgentState,
  terms: readonly string[],
  agents: Record<AgentId, AgentState>,
  folderPathById?: ReadonlyMap<string, string>,
): ThreadMatch | null {
  const titleLower = thread.info.title.toLowerCase();
  if (terms.every((t) => titleLower.includes(t))) {
    return { thread, snippet: null };
  }

  const sources: string[] = [];
  const seen = new Set<AgentId>();

  if (thread.folderId && folderPathById) {
    const path = folderPathById.get(thread.folderId);
    if (path) sources.push(path);
  }
  if (thread.info.branch) sources.push(thread.info.branch);

  const collect = (agent: AgentState, isRoot: boolean) => {
    if (seen.has(agent.info.id)) return;
    seen.add(agent.info.id);
    if (!isRoot) sources.push(agent.info.title);
    if (agent.activity) sources.push(agent.activity);
    for (const task of agent.tasks) {
      sources.push(task.title);
      if (task.detail) sources.push(task.detail);
      if (task.note) sources.push(task.note);
    }
    for (const item of agent.transcript) {
      const text = itemText(item);
      if (text) sources.push(text);
    }
    for (const childId of agent.children) {
      const child = agents[childId];
      if (child) collect(child, false);
    }
  };
  collect(thread, true);

  const combined = `${titleLower}\n${sources.join("\n").toLowerCase()}`;
  if (!terms.every((t) => combined.includes(t))) return null;

  // Prefer a source that contains all terms, else the first source containing a term not in the title.
  const missingFromTitle = terms.filter((t) => !titleLower.includes(t));
  const bestSource =
    sources.find((s) => {
      const low = s.toLowerCase();
      return terms.every((t) => low.includes(t));
    }) ??
    sources.find((s) => {
      const low = s.toLowerCase();
      return missingFromTitle.some((t) => low.includes(t));
    });

  const anchor = missingFromTitle[0] ?? terms[0];
  return {
    thread,
    snippet: bestSource ? excerpt(bestSource, anchor) : null,
  };
}

function itemText(item: TranscriptItem): string | null {
  switch (item.kind) {
    case "user":
    case "text":
    case "mention":
    case "external":
      return item.text || null;
    case "focus":
      return item.path;
    default:
      return null;
  }
}

/** About `MAX_SNIPPET` characters of `raw` around `term`, on one line. */
export function excerpt(raw: string, term: string): string {
  const flat = raw.replace(/\s+/g, " ").trim();
  if (flat.length <= MAX_SNIPPET) return flat;
  const at = flat.toLowerCase().indexOf(term);
  if (at < 0) return `${flat.slice(0, MAX_SNIPPET - 1)}…`;
  const start = Math.max(0, at - SNIPPET_RADIUS);
  const end = Math.min(flat.length, start + MAX_SNIPPET);
  const prefix = start > 0 ? "…" : "";
  const suffix = end < flat.length ? "…" : "";
  return `${prefix}${flat.slice(start, end).trim()}${suffix}`;
}

/**
 * Filters a folder tree to matches in `matchedIds`. If a folder's own name matches
 * `query`, the folder and its contents stay visible. Empty non-matching folders are hidden.
 */
export function filterFolderTree(
  tree: ThreadsTree,
  query: string,
  matchedIds: ReadonlySet<AgentId>,
): ThreadsTree {
  const terms = queryTerms(query);
  if (terms.length === 0) return tree;

  const filterNode = (node: FolderNode): FolderNode | null => {
    const nameLower = node.folder.name.toLowerCase();
    if (terms.every((t) => nameLower.includes(t))) return node;
    const folders = node.folders.map(filterNode).filter((n): n is FolderNode => n !== null);
    const threads = node.threads.filter((t) => matchedIds.has(t.info.id));
    if (folders.length === 0 && threads.length === 0) return null;
    return { ...node, folders, threads };
  };

  return {
    folders: tree.folders.map(filterNode).filter((n): n is FolderNode => n !== null),
    threads: tree.threads.filter((t) => matchedIds.has(t.info.id)),
  };
}
