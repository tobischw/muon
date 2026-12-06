import { highlightRanges, highlightSegments, type TextRange } from "./search";
import { MATCH_MARK } from "./styles";

type HighlightedProps = { text: string } & ({ query: string; ranges?: never } | { ranges: readonly TextRange[]; query?: never });

/** `text` with what matched marked: the query's words, or ranges the caller worked out (a regex hit). */
export function Highlighted({ text, query, ranges }: HighlightedProps) {
  const runs = highlightSegments(text, ranges ?? highlightRanges(text, query ?? ""));
  return runs.map((run, i) =>
    run.match ? (
      <mark key={i} className={MATCH_MARK}>
        {run.text}
      </mark>
    ) : (
      run.text
    ),
  );
}
