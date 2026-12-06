import type { TextRange } from "@/components/search/search";
import type { SearchOptions } from "@/lib/protocol";
import type { FileTarget } from "@/store/ui";

/** Where the query matches in a line, as a 1-based editor target; just the line if it can't be found. */
export function matchTarget(text: string, line: number, query: string, options: SearchOptions): FileTarget {
  const pattern = toRegExp(query, options);
  const match = pattern ? pattern.exec(text) : null;
  if (!match || match[0].length === 0) return { line };
  return { line, startColumn: match.index + 1, endColumn: match.index + match[0].length + 1 };
}

export function toRegExp(query: string, { regex, caseSensitive }: SearchOptions): RegExp | null {
  try {
    const source = regex ? query : query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    return new RegExp(source, caseSensitive ? "" : "i");
  } catch {
    return null;
  }
}

/** How much of a line to keep before a match, so a deep indent or long prefix doesn't push it out of view. */
const LEAD = 24;

/** A hit's line as listed: trimmed, cut to a little context before the match, and where the match now sits. */
export function hitPreview(text: string, { startColumn, endColumn }: FileTarget): { text: string; ranges: TextRange[] } {
  if (startColumn === undefined || endColumn === undefined) return { text: text.trim(), ranges: [] };
  const start = startColumn - 1;
  const from = Math.max(0, start - LEAD);
  const lead = `${from > 0 ? "…" : ""}${text.slice(from, start).trimStart()}`;
  return { text: lead + text.slice(start), ranges: [{ start: lead.length, end: lead.length + endColumn - startColumn }] };
}
