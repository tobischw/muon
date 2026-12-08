// What the docs read out of a page's markdown: heading anchors for "On this page", and the
// roadmap's status words, which render with a status color.

export interface Heading {
  id: string;
  text: string;
  level: 2 | 3;
}

/** A heading's anchor: "Running a relay" → "running-a-relay". */
export function slugify(text: string): string {
  return text
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[^\p{Letter}\p{Number}\s-]/gu, "")
    .trim()
    .replace(/[\s-]+/g, "-");
}

/** Inline markdown reduced to the text it shows: links, code and emphasis lose their markup. */
export function plainText(inline: string): string {
  return inline
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/`([^`]*)`/g, "$1")
    .replace(/(\*\*|__)(.+?)\1/g, "$2")
    .replace(/(\*|_)(.+?)\1/g, "$2")
    .trim();
}

/** The page's second- and third-level headings, in order, skipping fenced code. */
export function headingsOf(markdown: string): Heading[] {
  const headings: Heading[] = [];
  let fence: string | null = null;
  for (const line of markdown.split("\n")) {
    const opener = line.match(/^\s*(```|~~~)/);
    if (opener) {
      if (fence === null) fence = opener[1];
      else if (opener[1] === fence) fence = null;
      continue;
    }
    if (fence !== null) continue;
    const match = line.match(/^(##|###)\s+(.+?)\s*#*\s*$/);
    if (!match) continue;
    const text = plainText(match[2]);
    headings.push({ id: slugify(text), text, level: match[1].length as 2 | 3 });
  }
  return headings;
}

/** The page's title: its first-level heading. */
export function titleOf(markdown: string): string | undefined {
  const match = markdown.match(/^#\s+(.+)$/m);
  return match ? plainText(match[1]) : undefined;
}

/** Lines that open something other than a paragraph: headings, images, tables, quotes, lists, fences, HTML. */
const NOT_PROSE = /^\s*(#|!\[|\||>|[-*+]\s|\d+\.\s|```|~~~|<)/;

/**
 * The page's first paragraph as plain text, for search results and link previews: whole when it
 * fits in `max` characters, else cut after a sentence or, failing that, between words.
 */
export function descriptionOf(markdown: string, max = 160): string | undefined {
  const lines = markdown.split("\n");
  const start = lines.findIndex((line) => line.trim() && !NOT_PROSE.test(line));
  if (start < 0) return undefined;
  const end = lines.findIndex((line, i) => i > start && !line.trim());
  const text = plainText(lines.slice(start, end < 0 ? undefined : end).join(" ")).replace(/\s+/g, " ");
  return clip(text, max);
}

function clip(text: string, max: number): string {
  if (text.length <= max) return text;
  const sentenceEnd = Math.max(...[...text.slice(0, max + 1).matchAll(/[.!?](?=\s)/g)].map((match) => match.index + 1));
  // A sentence that ends past halfway reads better than a cut, if shorter.
  if (sentenceEnd > max / 2) return text.slice(0, sentenceEnd);
  const space = text.lastIndexOf(" ", max - 1);
  return `${text.slice(0, space).replace(/[\s,;:–—-]+$/, "")}…`;
}

export type Status = "done" | "working" | "idle";

/** Roadmap table cells that are exactly one of these words show as a status. */
const STATUSES: Record<string, Status> = {
  Shipped: "done",
  "In progress": "working",
  Planned: "idle",
};

export function statusOf(text: string): Status | undefined {
  return STATUSES[text.trim()];
}
