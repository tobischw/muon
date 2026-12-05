// The Marketplace list's paging: which page to ask for next, and what a response does to the list.
// Pure: each step returns the next state and, at most, one request for the hook to send. A request
// carries a ticket; a response whose ticket isn't the one pending is stale and dropped, so a slow
// answer for an older query never lands in the new list.
import type { MarketplaceEntry, MarketplaceQuery, MarketplaceResults, MarketplaceSort, MarketplaceSourceSummary } from "@/lib/protocol";
import { contributesQuery } from "./contributes";

/** The engine's ceiling for `pageSize`. */
export const MAX_PAGE_SIZE = 200;

export interface MarketplaceFilter {
  text: string;
  category: string | null;
  /** One contribution kind, or null for any. */
  contributes: string | null;
  /** One source id, or null for every enabled source. */
  source: string | null;
  sort: MarketplaceSort;
}

/** The Sort menu's choices besides the default, relevance (featured first when browsing). */
export const SORT_OPTIONS: readonly { value: MarketplaceSort; label: string }[] = [
  { value: "downloads", label: "Most downloaded" },
  { value: "rating", label: "Top rated" },
  { value: "updated", label: "Recently updated" },
  { value: "name", label: "Name" },
];

/**
 * `filter` changes what's listed: a new one starts over from the top. `refresh` only changes how
 * entries read (a source refetched, something installed): the shown list is reloaded in place.
 */
export interface ListKeys {
  filter: string;
  refresh: string;
}

export function listKeys(filter: MarketplaceFilter, sources: readonly MarketplaceSourceSummary[], generation: number): ListKeys {
  const enabled = sources.filter((s) => s.enabled).map((s) => s.id);
  return {
    filter: JSON.stringify([filter.text, filter.category, filter.contributes, filter.source, filter.sort, enabled]),
    refresh: JSON.stringify([sources.map((s) => s.fetchedAt), generation]),
  };
}

/** first: the first page of a new filter. more: the page after the last one shown. refresh: everything shown, again. */
export type PageMode = "first" | "more" | "refresh";

export interface PageRequest {
  ticket: number;
  mode: PageMode;
  query: MarketplaceQuery;
}

export interface MarketplaceList {
  filter: MarketplaceFilter;
  keys: ListKeys | null;
  /** The filter key the entries answer. Lags behind `keys.filter` until a new filter's first page lands. */
  shownKey: string | null;
  /** The shown entries came from a text search (relevance order, counted as results). */
  searching: boolean;
  /** The shown entries are in a chosen sort, so featured ones aren't pulled to the top. */
  sorted: boolean;
  entries: MarketplaceEntry[];
  total: number;
  nextCursor: string | null;
  pending: PageRequest | null;
  /** A refresh asked for while a page was loading; it runs once that page lands. */
  refreshQueued: boolean;
  error: { message: string; mode: PageMode } | null;
  lastTicket: number;
}

export interface Step {
  state: MarketplaceList;
  request: PageRequest | null;
}

export const emptyList: MarketplaceList = {
  filter: { text: "", category: null, contributes: null, source: null, sort: "relevance" },
  keys: null,
  shownKey: null,
  searching: false,
  sorted: false,
  entries: [],
  total: 0,
  nextCursor: null,
  pending: null,
  refreshQueued: false,
  error: null,
  lastTicket: 0,
};

/** Brings the list in line with the current filter and keys. */
export function sync(state: MarketplaceList, filter: MarketplaceFilter, keys: ListKeys): Step {
  if (keys.filter !== state.keys?.filter) {
    // Keep showing the old entries until the new first page replaces them.
    return send({ ...state, filter, keys, refreshQueued: false, error: null }, "first");
  }
  if (keys.refresh === state.keys.refresh) return { state, request: null };
  const next = { ...state, keys };
  // Don't drop a page the user scrolled for: reload once it's in.
  if (state.pending?.mode === "more") return { state: { ...next, refreshQueued: true }, request: null };
  return refresh(next);
}

/** The next page, when there is one and nothing is loading or failed. */
export function loadMore(state: MarketplaceList): Step {
  if (!canLoadMore(state)) return { state, request: null };
  return send(state, "more");
}

export function canLoadMore(state: MarketplaceList): boolean {
  return state.pending === null && state.error === null && state.nextCursor !== null && isCurrent(state);
}

/** Sends the failed request again. */
export function retry(state: MarketplaceList): Step {
  if (!state.error || state.pending) return { state, request: null };
  const { mode } = state.error;
  const next = { ...state, error: null };
  return mode === "refresh" ? refresh(next) : send(next, mode);
}

export function received(state: MarketplaceList, ticket: number, results: MarketplaceResults): Step {
  const { pending } = state;
  if (pending?.ticket !== ticket) return { state, request: null };
  const next: MarketplaceList = {
    ...state,
    shownKey: state.keys?.filter ?? null,
    searching: state.filter.text !== "",
    sorted: state.filter.sort !== "relevance",
    entries: pending.mode === "more" ? appendUnique(state.entries, results.entries) : appendUnique([], results.entries),
    total: results.total,
    nextCursor: results.nextCursor,
    pending: null,
    refreshQueued: false,
    error: null,
  };
  return state.refreshQueued ? refresh(next) : { state: next, request: null };
}

export function failed(state: MarketplaceList, ticket: number, message: string): Step {
  const { pending } = state;
  if (pending?.ticket !== ticket) return { state, request: null };
  const error = { message, mode: pending.mode };
  if (pending.mode === "first") {
    // The old entries belong to another filter; show the error alone.
    const next = { ...state, shownKey: state.keys?.filter ?? null, entries: [], total: 0, nextCursor: null, pending: null, refreshQueued: false, error };
    return { state: next, request: null };
  }
  const next = { ...state, pending: null, refreshQueued: false, error };
  return state.refreshQueued ? refresh(next) : { state: next, request: null };
}

/** Whether the entries answer the current filter. */
export function isCurrent(state: MarketplaceList): boolean {
  return state.keys !== null && state.shownKey === state.keys.filter;
}

/** "128 extensions" while browsing, "12 results" while searching; null when there are none. */
export function countLabel(total: number, searching: boolean): string | null {
  if (total <= 0) return null;
  const noun = searching ? "result" : "extension";
  return `${total.toLocaleString("en-US")} ${total === 1 ? noun : `${noun}s`}`;
}

/** `incoming` after `existing`, skipping entries already listed (servers can shift results between pages). */
export function appendUnique(existing: readonly MarketplaceEntry[], incoming: readonly MarketplaceEntry[]): MarketplaceEntry[] {
  const seen = new Set(existing.map(entryKey));
  const out = [...existing];
  for (const entry of incoming) {
    const key = entryKey(entry);
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(entry);
  }
  return out;
}

export function entryKey(entry: Pick<MarketplaceEntry, "id" | "source">): string {
  return `${entry.source}\0${entry.id}`;
}

/** Reloads what's shown in one request, or starts over when nothing current is shown. */
function refresh(state: MarketplaceList): Step {
  if (!isCurrent(state) || state.entries.length === 0) return send(state, "first");
  return send(state, "refresh");
}

function send(state: MarketplaceList, mode: PageMode): Step {
  const { text, category, contributes, source, sort } = state.filter;
  const query: MarketplaceQuery = { text, category, contributes: contributesQuery(contributes), source, sort };
  if (mode === "more") query.cursor = state.nextCursor;
  if (mode === "refresh") query.pageSize = Math.min(state.entries.length, MAX_PAGE_SIZE);
  const request = { ticket: state.lastTicket + 1, mode, query };
  return { state: { ...state, pending: request, lastTicket: request.ticket }, request };
}
