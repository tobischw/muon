// GitHub-style heading anchors for rendered markdown files: `## Get started` gets `id="get-started"`,
// so a README's `#get-started` links land on it.

/** The parts of a hast tree the heading plugin reads and writes. */
interface HastNode {
  type: string;
  tagName?: string;
  value?: string;
  properties?: Record<string, unknown>;
  children?: HastNode[];
}

/** Ids GitHub's sanitizer gave to ids written in the markdown's own HTML. */
export const CLOBBER_PREFIX = "user-content-";

const HEADING = /^h[1-6]$/;
/** What github-slugger keeps: letters, marks, numbers, connector punctuation, hyphens and spaces. */
const UNSLUGGABLE = /[^\p{L}\p{M}\p{N}\p{Pc}\- ]/gu;

/** A slugger for one document: repeats of a heading get `-1`, `-2`, … like on GitHub. */
export function createSlugger(): (text: string) => string {
  const seen = new Map<string, number>();
  return (text) => {
    const base = text.toLowerCase().replace(UNSLUGGABLE, "").replace(/ /g, "-");
    let slug = base;
    let count = seen.get(base) ?? 0;
    while (seen.has(slug)) slug = `${base}-${++count}`;
    seen.set(base, count);
    seen.set(slug, 0);
    return slug;
  };
}

/** Rehype plugin: gives each heading without an id its slug. Runs after sanitizing, so the ids stay unprefixed. */
export function rehypeHeadingIds() {
  return (tree: HastNode) => {
    const slug = createSlugger();
    const visit = (node: HastNode) => {
      if (node.type === "element" && node.tagName && HEADING.test(node.tagName)) {
        node.properties ??= {};
        if (!node.properties.id) node.properties.id = slug(textOf(node));
        return;
      }
      node.children?.forEach(visit);
    };
    visit(tree);
  };
}

function textOf(node: HastNode): string {
  if (node.type === "text") return node.value ?? "";
  return node.children?.map(textOf).join("") ?? "";
}

/**
 * The element ids an in-page link (`#Tour`) may mean, in order: as written, the prefixed id the
 * sanitizer gives an HTML `id`/`name`, and both lowercased, since GitHub matches anchors case-insensitively.
 */
export function anchorIds(hash: string): string[] {
  let id = hash.replace(/^#/, "");
  try {
    id = decodeURIComponent(id);
  } catch {
    // A stray `%`: use the anchor as written.
  }
  if (!id) return [];
  const lower = id.toLowerCase();
  return [...new Set([id, CLOBBER_PREFIX + id, lower, CLOBBER_PREFIX + lower])];
}
