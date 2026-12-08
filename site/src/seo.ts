// What search engines and link previews (Slack, iMessage, X, LinkedIn, Discord) read about each
// page: its title, description, address and social card. Crawlers don't run JavaScript, so the
// build writes these into every page's static HTML (vite.config.ts). Free of Vite globals, so the
// build, the tests and tools/brand (which draws the cards) can all import it.
import { descriptionOf, titleOf } from "./docs/markdown.ts";
import { pathOf } from "./docs/routes.ts";
import { downloadUrl, fileUrl, pageUrl } from "./urls.ts";

export const SITE_NAME = "Muon";

export const LANDING_TITLE = "Muon: the next generation of the IDE";

const LANDING_DESCRIPTION =
  "Muon is a development environment where agents write the code. Each task gets its own thread, branch and subagents, and you follow every agent as it works.";

/** The size every social card is drawn at: the large card X, LinkedIn and Slack show. */
export const CARD_SIZE = { width: 1200, height: 630 } as const;

/** A social card: the app icon and name, maybe a label after it, and a line below. tools/brand draws them. */
export interface Card {
  /** The image's path from the site root. */
  path: string;
  label?: string;
  line: string;
}

export const CARDS = {
  landing: { path: "/og.png", line: "A desktop app for running coding agents." },
  docs: { path: "/og-docs.png", label: "Docs", line: "Guides to threads, agents and models." },
} satisfies Record<string, Card>;

/** What a card shows, for people who can't see it. */
function cardAlt(card: Card): string {
  return `${SITE_NAME}${card.label ? ` ${card.label}` : ""}. ${card.line}`;
}

export interface PageMeta {
  /** The page's path from the site root. The 404 page has none: it has no address of its own and isn't indexed. */
  path?: string;
  title: string;
  description: string;
  type: "website" | "article";
  card: Card;
  /** Structured data for search results. */
  jsonLd?: object;
}

/** Where index.html takes each page's tags. */
const HEAD_SLOT = "<!-- page head: title, description, social card (site/src/seo.ts) -->";

export function landingPage(version: string): PageMeta {
  return {
    path: "/",
    title: LANDING_TITLE,
    description: LANDING_DESCRIPTION,
    type: "website",
    card: CARDS.landing,
    jsonLd: {
      "@context": "https://schema.org",
      "@type": "SoftwareApplication",
      name: SITE_NAME,
      description: LANDING_DESCRIPTION,
      url: pageUrl("/"),
      image: fileUrl(CARDS.landing.path),
      applicationCategory: "DeveloperApplication",
      operatingSystem: "macOS",
      softwareVersion: version,
      downloadUrl: downloadUrl(version),
      offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
    },
  };
}

/** A docs page's title, the same in its static HTML as once the page has loaded. */
export function docsTitle(slug: string, heading: string | undefined): string {
  return slug && heading ? `${heading} · Muon docs` : "Muon docs";
}

export function docsPage(slug: string, markdown: string): PageMeta {
  return {
    path: pathOf(slug),
    title: docsTitle(slug, titleOf(markdown)),
    description: descriptionOf(markdown) ?? LANDING_DESCRIPTION,
    type: "article",
    card: CARDS.docs,
  };
}

export const NOT_FOUND_PAGE: PageMeta = {
  title: "Page not found · Muon",
  description: LANDING_DESCRIPTION,
  type: "website",
  card: CARDS.landing,
};

/** The page's tags for the <head>, indented to sit in index.html. */
export function headTags(page: PageMeta): string {
  const url = page.path === undefined ? undefined : pageUrl(page.path);
  const image = fileUrl(page.card.path);
  const tags = [
    `<title>${escape(page.title)}</title>`,
    meta("name", "description", page.description),
    url ? `<link rel="canonical" href="${escape(url)}" />` : meta("name", "robots", "noindex"),
    meta("property", "og:type", page.type),
    meta("property", "og:site_name", SITE_NAME),
    meta("property", "og:title", page.title),
    meta("property", "og:description", page.description),
    url && meta("property", "og:url", url),
    meta("property", "og:image", image),
    meta("property", "og:image:type", "image/png"),
    meta("property", "og:image:width", String(CARD_SIZE.width)),
    meta("property", "og:image:height", String(CARD_SIZE.height)),
    meta("property", "og:image:alt", cardAlt(page.card)),
    meta("name", "twitter:card", "summary_large_image"),
    meta("name", "twitter:title", page.title),
    meta("name", "twitter:description", page.description),
    meta("name", "twitter:image", image),
    meta("name", "twitter:image:alt", cardAlt(page.card)),
    // "<" escaped, so no string in the data can close the script.
    page.jsonLd && `<script type="application/ld+json">${JSON.stringify(page.jsonLd).replaceAll("<", "\\u003c")}</script>`,
  ];
  return tags.filter(Boolean).join("\n    ");
}

/** index.html with the page's tags in its slot. */
export function withHead(template: string, page: PageMeta): string {
  if (!template.includes(HEAD_SLOT)) throw new Error(`index.html has no ${HEAD_SLOT}`);
  return template.replace(HEAD_SLOT, () => headTags(page));
}

/** The sitemap of every page that has an address. */
export function sitemap(pages: PageMeta[]): string {
  const urls = pages.flatMap((page) => (page.path === undefined ? [] : [`  <url><loc>${escape(pageUrl(page.path))}</loc></url>`]));
  return `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls.join("\n")}\n</urlset>\n`;
}

/**
 * Crawlers read robots.txt only at a domain root, so under a base path (a GitHub project page) this
 * one is ignored; it costs nothing and takes effect once the site moves to its own domain.
 */
export function robotsTxt(): string {
  return `User-agent: *\nAllow: /\n\nSitemap: ${fileUrl("/sitemap.xml")}\n`;
}

function meta(key: "name" | "property", name: string, content: string): string {
  return `<meta ${key}="${name}" content="${escape(content)}" />`;
}

function escape(text: string): string {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
}
