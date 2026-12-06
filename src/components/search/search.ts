// What every search field shares: how a query matches text, which parts of a result to highlight,
// what the field's keys do, and how its match count reads.

/** The words of a query, lowercased; an empty or blank query has none. */
export function queryWords(query: string): string[] {
  return query.trim().toLowerCase().split(/\s+/).filter(Boolean);
}

/** Every word of the query appears somewhere in `text`, ignoring case. An empty query matches all. */
export function matchesQuery(text: string, query: string): boolean {
  const haystack = text.toLowerCase();
  return queryWords(query).every((word) => haystack.includes(word));
}

/** A run of characters to highlight, `end` exclusive. */
export interface TextRange {
  start: number;
  end: number;
}

/** Where the query's words occur in `text`, ignoring case: sorted, with overlapping runs merged. */
export function highlightRanges(text: string, query: string): TextRange[] {
  const haystack = text.toLowerCase();
  const found: TextRange[] = [];
  for (const word of queryWords(query)) {
    for (let at = haystack.indexOf(word); at >= 0; at = haystack.indexOf(word, at + word.length)) {
      found.push({ start: at, end: at + word.length });
    }
  }
  found.sort((a, b) => a.start - b.start);
  const merged: TextRange[] = [];
  for (const range of found) {
    const last = merged.at(-1);
    if (last && range.start <= last.end) last.end = Math.max(last.end, range.end);
    else merged.push({ ...range });
  }
  return merged;
}

export interface TextSegment {
  text: string;
  match: boolean;
}

/** `text` cut into plain and matched runs, in order; ranges outside the text are clipped. */
export function highlightSegments(text: string, ranges: readonly TextRange[]): TextSegment[] {
  const segments: TextSegment[] = [];
  let at = 0;
  for (const { start, end } of ranges) {
    const from = Math.max(start, at);
    const to = Math.min(end, text.length);
    if (to <= from) continue;
    if (from > at) segments.push({ text: text.slice(at, from), match: false });
    segments.push({ text: text.slice(from, to), match: true });
    at = to;
  }
  if (at < text.length) segments.push({ text: text.slice(at), match: false });
  return segments;
}

/**
 * What a key in a search field does: Escape clears the text, or leaves the field when it's
 * already empty; ↓ moves into the results; Enter (⇧Enter) steps to the next (previous) match.
 */
export type SearchKeyAction = "clear" | "leave" | "results" | "next" | "previous";

export function searchKeyAction(key: string, shift: boolean, hasText: boolean): SearchKeyAction | null {
  switch (key) {
    case "Escape":
      return hasText ? "clear" : "leave";
    case "ArrowDown":
      return "results";
    case "Enter":
      return shift ? "previous" : "next";
    default:
      return null;
  }
}

export const NO_MATCHES = "No matches";

/** How a field shows its match count: the number, or "No matches". */
export function matchCountLabel(count: number): string {
  return count === 0 ? NO_MATCHES : count.toLocaleString("en-US");
}

/**
 * The row to focus after ↑/↓ from row `at` of `length`: -1 means above the first, back to the
 * search field. The last row stays put.
 */
export function stepIndex(at: number, key: "ArrowDown" | "ArrowUp", length: number): number {
  return key === "ArrowDown" ? Math.min(at + 1, length - 1) : at - 1;
}
