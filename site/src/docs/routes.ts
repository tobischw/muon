// Paths to docs pages and back, and each page's place in reading order.
import { DOCS, type DocGroup, type DocPage } from "./nav.ts";

export const DOCS_BASE = "/docs";

export const PAGES: DocPage[] = DOCS.flatMap((group) => group.pages);

export function pathOf(slug: string): string {
  return slug ? `${DOCS_BASE}/${slug}` : DOCS_BASE;
}

/** The slug a path names, or null when the path isn't under /docs. */
export function slugOf(path: string): string | null {
  const trimmed = path.replace(/\/+$/, "");
  if (trimmed === DOCS_BASE) return "";
  if (!trimmed.startsWith(`${DOCS_BASE}/`)) return null;
  return trimmed.slice(DOCS_BASE.length + 1);
}

/** Where the page at `slug` may be, relative to this folder: pages/<slug>.md or pages/<slug>/index.md. */
export function markdownFiles(slug: string): string[] {
  return slug ? [`pages/${slug}.md`, `pages/${slug}/index.md`] : ["pages/index.md"];
}

export function pageFor(slug: string): DocPage | undefined {
  return PAGES.find((page) => page.slug === slug);
}

export function groupOf(slug: string): DocGroup | undefined {
  return DOCS.find((group) => group.pages.some((page) => page.slug === slug));
}

/** The pages before and after `slug` in reading order, across groups. */
export function neighbors(slug: string): { previous?: DocPage; next?: DocPage } {
  const index = PAGES.findIndex((page) => page.slug === slug);
  if (index < 0) return {};
  return { previous: PAGES[index - 1], next: PAGES[index + 1] };
}
