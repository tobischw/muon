// Citations in an answer: numbered links to the pages it draws on, placed where the provider
// cited them. Pure.
import type { Citation } from "@/store/citations";

/** Starts the title of a link that is a citation; the rest is the page's title. */
const CITATION_TITLE = "muon-cite:";

/**
 * The answer's Markdown with a `[n]` link after each cited part (before any whitespace that ends
 * it). A page cited again keeps its number.
 */
export function citedMarkdown(text: string, citations: readonly Citation[] | undefined): string {
  if (!citations?.length) return text;
  const numbers = new Map<string, number>();
  const ordered = citations.filter((c) => c.at <= text.length).sort((a, b) => a.at - b.at);
  let out = "";
  let last = 0;
  for (const { at, sources } of ordered) {
    let end = at;
    while (end > last && /\s/.test(text[end - 1])) end--;
    out += text.slice(last, end);
    last = end;
    for (const source of sources) {
      const n = numbers.get(source.url) ?? numbers.size + 1;
      numbers.set(source.url, n);
      const url = source.url.replace(/[<>\s]/g, encodeURIComponent);
      const title = (source.title ?? "").replace(/["\\\n]/g, "");
      out += `[${n}](<${url}> "${CITATION_TITLE}${title}")`;
    }
  }
  return out + text.slice(last);
}

/** For a link's title: the cited page's title ("" when it has none), or null when it isn't a citation. */
export function citationTitle(title: string | undefined): string | null {
  return title?.startsWith(CITATION_TITLE) ? title.slice(CITATION_TITLE.length) : null;
}
