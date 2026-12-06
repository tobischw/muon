// The threads ⌘K finds: every project's, Done ones included, ranked for jumping to. Pure.
import { defaultFilter } from "cmdk";
import { shallow } from "zustand/shallow";
import { queryWords } from "@/components/search/search";
import { isThreadLive } from "@/features/agents/thread-live";
import { excerpt } from "@/features/agents/thread-search";
import { lastActivityAt } from "@/features/agents/thread-sort";
import type { AgentId, AgentStatus, ProjectId } from "@/lib/protocol";
import type { AgentState, TranscriptItem } from "@/store/agents";

export const THREAD_RESULTS = 20;
export const RECENT_THREADS = 5;

const WEEK_MS = 7 * 24 * 60 * 60 * 1000;

export interface PaletteThread {
  thread: AgentState;
  /** The matched message text when the query hit outside the title; null for a title match. */
  snippet: string | null;
}

/**
 * Threads whose title, user messages or final answers contain every term of `query`, best first:
 * title matches above message matches, with a small boost for live and recently active threads.
 * Only threads of `projects` (the known ones) are listed, since opening one opens its project.
 */
export function searchPaletteThreads(
  agents: Record<AgentId, AgentState>,
  query: string,
  projects: ReadonlySet<ProjectId>,
  now: number,
  limit = THREAD_RESULTS,
): PaletteThread[] {
  const terms = queryWords(query);
  if (terms.length === 0) return [];
  const scored: { match: PaletteThread; score: number; activity: number }[] = [];
  for (const thread of rootThreads(agents, projects)) {
    const match = matchThread(thread, terms);
    if (!match) continue;
    const activity = lastActivityAt(thread, agents);
    const live = isThreadLive(thread, agents, now) ? 0.5 : 0;
    // At most 0.4 and halving every week: never lifts a message match above a title match.
    const recency = 0.4 * 0.5 ** (Math.max(0, now - activity) / WEEK_MS);
    scored.push({ match, score: (match.snippet === null ? 2 : 1) + live + recency, activity });
  }
  return scored
    .sort((a, b) => b.score - a.score || b.activity - a.activity)
    .slice(0, limit)
    .map((s) => s.match);
}

/** The most recently active threads outside Done, for ⌘K before anything is typed. */
export function recentPaletteThreads(
  agents: Record<AgentId, AgentState>,
  projects: ReadonlySet<ProjectId>,
  limit = RECENT_THREADS,
): AgentState[] {
  return rootThreads(agents, projects)
    .filter((t) => !t.archived)
    .map((thread) => ({ thread, activity: lastActivityAt(thread, agents) }))
    .sort((a, b) => b.activity - a.activity)
    .slice(0, limit)
    .map((t) => t.thread);
}

/** A thread row as ⌘K shows it: just what the row displays, so two rows compare by value. */
export interface PaletteRow {
  id: AgentId;
  title: string;
  status: AgentStatus;
  projectId: ProjectId;
  /** As in `PaletteThread`. */
  snippet: string | null;
}

/** The rows for what's typed: the threads matching it, or the most recent ones before anything is. */
export function paletteRows(
  agents: Record<AgentId, AgentState>,
  search: string,
  projects: ReadonlySet<ProjectId>,
  now: number,
): PaletteRow[] {
  const found =
    search.trim() === ""
      ? recentPaletteThreads(agents, projects).map((thread) => ({ thread, snippet: null }))
      : searchPaletteThreads(agents, search, projects, now);
  return found.map(({ thread, snippet }) => ({
    id: thread.info.id,
    title: thread.info.title,
    status: thread.status,
    projectId: thread.info.projectId,
    snippet,
  }));
}

/** Whether two lists show the same rows in the same order, so ⌘K can keep what it rendered. */
export function sameRows(a: readonly PaletteRow[], b: readonly PaletteRow[]): boolean {
  return a.length === b.length && a.every((row, i) => shallow(row, b[i]));
}

const THREAD_VALUE = "thread:";

/** A thread row's cmdk value: carries its rank, which `paletteFilter` turns into a score. */
export function threadItemValue(id: AgentId, rank: number): string {
  return `${THREAD_VALUE}${rank}:${id}`;
}

/**
 * The palette's cmdk filter. Thread rows are already matched and ranked here: they keep that
 * order, scored below a close command match, so typing a command's name still puts it first.
 * Every other row uses cmdk's own scoring.
 */
export function paletteFilter(value: string, search: string, keywords?: string[]): number {
  if (!value.startsWith(THREAD_VALUE)) return defaultFilter(value, search, keywords);
  const rank = Number.parseInt(value.slice(THREAD_VALUE.length), 10);
  return Number.isNaN(rank) ? 0 : 0.5 - Math.min(rank, 100) * 0.001;
}

/** Top-level threads of known projects, as the sidebar lists them. */
function rootThreads(agents: Record<AgentId, AgentState>, projects: ReadonlySet<ProjectId>): AgentState[] {
  return Object.values(agents).filter(
    (a) => (a.info.parentId === null || !agents[a.info.parentId]) && projects.has(a.info.projectId),
  );
}

function matchThread(thread: AgentState, terms: readonly string[]): PaletteThread | null {
  const title = thread.info.title.toLowerCase();
  if (terms.every((t) => title.includes(t))) return { thread, snippet: null };
  const index = transcriptIndex(thread.transcript);
  if (!terms.every((t) => title.includes(t) || index.lower.includes(t))) return null;
  const missing = terms.filter((t) => !title.includes(t));
  // The snippet: a text holding every term the title lacks, else one holding some of them.
  const all = index.lowerTexts.findIndex((text) => missing.every((t) => text.includes(t)));
  const best = all >= 0 ? all : index.lowerTexts.findIndex((text) => missing.some((t) => text.includes(t)));
  return { thread, snippet: best >= 0 ? excerpt(index.texts[best], missing[0]) : null };
}

interface TranscriptIndex {
  /** The user's messages and the thread's final answers, in order. */
  texts: string[];
  lowerTexts: string[];
  /** All of them, lowercased and joined, for a quick test before looking for a snippet. */
  lower: string;
}

// Built once per transcript version: the reducer makes a new array whenever the transcript changes.
const indexes = new WeakMap<readonly TranscriptItem[], TranscriptIndex>();

/**
 * What ⌘K searches in a transcript: the user's messages and each turn's final answer (the last
 * text before the turn ended). Thinking, tool output and intermediate text stay out, so the
 * index stays small on long histories.
 */
export function transcriptIndex(transcript: readonly TranscriptItem[]): TranscriptIndex {
  const cached = indexes.get(transcript);
  if (cached) return cached;
  const texts: string[] = [];
  let answer: string | null = null;
  const endTurn = () => {
    if (answer) texts.push(answer);
    answer = null;
  };
  for (const item of transcript) {
    switch (item.kind) {
      case "user":
      case "mention":
        endTurn();
        if (item.text) texts.push(item.text);
        break;
      case "text":
        answer = item.text;
        break;
      case "turnEnd":
      case "outcome":
        endTurn();
        break;
    }
  }
  endTurn();
  const lowerTexts = texts.map((t) => t.toLowerCase());
  const index = { texts, lowerTexts, lower: lowerTexts.join("\n") };
  indexes.set(transcript, index);
  return index;
}
