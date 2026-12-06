// Raw HTML in markdown files (a README's centered hero `<picture>`, its `<a>` nav row), rendered
// the way GitHub does: parsed, then sanitized with GitHub's own allowlist.
import type { Options as ReactMarkdownOptions } from "react-markdown";
import rehypeRaw from "rehype-raw";
import rehypeSanitize, { defaultSchema, type Options as Schema } from "rehype-sanitize";
import { rehypeHeadingIds } from "./heading-slugs";

/**
 * GitHub's sanitizer schema: layout tags (`p`/`div` `align`, `picture`, `source` `media`/`srcset`,
 * `img` `width`/`height`/`align`, `details`, `kbd`, `sub`, `sup`, …), no scripts, styles, iframes,
 * forms or event handlers, and only web and mail URLs. Ids the HTML sets are prefixed
 * `user-content-` so they can't clobber the app's own. A `<style>` goes with its contents, rather
 * than leaving its CSS behind as text.
 */
export const MARKDOWN_HTML_SCHEMA: Schema = { ...defaultSchema, strip: ["script", "style"] };

/** Parse, sanitize, then give headings their anchors (after sanitizing, so those ids stay unprefixed). */
export const HTML_REHYPE_PLUGINS: ReactMarkdownOptions["rehypePlugins"] = [
  rehypeRaw,
  [rehypeSanitize, MARKDOWN_HTML_SCHEMA],
  rehypeHeadingIds,
];

/** The sanitizer prefixes ids itself; prefixing footnote ids here too would double it. */
export const HTML_REMARK_REHYPE_OPTIONS: ReactMarkdownOptions["remarkRehypeOptions"] = { clobberPrefix: "" };
