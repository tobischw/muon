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
