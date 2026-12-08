import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { markdownFor } from "./docs/content";
import { PAGES, pathOf } from "./docs/routes";
import { CARD_SIZE, CARDS, docsPage, headTags, landingPage, NOT_FOUND_PAGE, robotsTxt, sitemap, withHead } from "./seo";
import { SITE_URL } from "./urls";

const site = (path: string) => new URL(`../${path}`, import.meta.url);

/** The content of the <meta> with that name or property. */
function metaContent(html: string, key: string): string | undefined {
  return html.match(new RegExp(`<meta (?:name|property)="${key}" content="([^"]*)"`))?.[1];
}

function canonical(html: string): string | undefined {
  return html.match(/<link rel="canonical" href="([^"]*)"/)?.[1];
}

/** The card's pixel size, from its PNG header. */
function pngSize(path: string): { width: number; height: number } {
  const png = readFileSync(site(`public${path}`));
  return { width: png.readUInt32BE(16), height: png.readUInt32BE(20) };
}

const SOCIAL_TAGS = [
  "description",
  "og:type",
  "og:site_name",
  "og:title",
  "og:description",
  "og:url",
  "og:image",
  "og:image:width",
  "og:image:height",
  "og:image:alt",
  "twitter:card",
  "twitter:title",
  "twitter:description",
  "twitter:image",
];

describe("page heads", () => {
  const landing = withHead(readFileSync(site("index.html"), "utf8"), landingPage("1.2.3"));
  const threads = headTags(docsPage("concepts/threads", markdownFor("concepts/threads")!));

  it("give the landing page a title, a card and absolute addresses", () => {
    expect(landing).toMatch(/<html lang="en">/);
    expect(landing).toContain("<title>Muon: the next generation of the IDE</title>");
    for (const tag of SOCIAL_TAGS) expect(metaContent(landing, tag), tag).toBeTruthy();
    expect(canonical(landing)).toBe(`${SITE_URL}/`);
    expect(metaContent(landing, "og:url")).toBe(`${SITE_URL}/`);
    expect(metaContent(landing, "og:image")).toBe(`${SITE_URL}/og.png`);
    expect(metaContent(landing, "twitter:image")).toBe(`${SITE_URL}/og.png`);
    expect(metaContent(landing, "twitter:card")).toBe("summary_large_image");
  });

  it("describe the app for search results", () => {
    const json = landing.match(/<script type="application\/ld\+json">(.*?)<\/script>/)?.[1];
    expect(JSON.parse(json!)).toMatchObject({
      "@type": "SoftwareApplication",
      name: "Muon",
      operatingSystem: "macOS",
      applicationCategory: "DeveloperApplication",
      softwareVersion: "1.2.3",
      downloadUrl: expect.stringContaining("/v1.2.3/Muon_1.2.3_aarch64.dmg"),
      offers: { price: "0" },
    });
  });

  it("give a docs page its own title, description and address", () => {
    expect(threads).toContain("<title>Threads · Muon docs</title>");
    for (const tag of SOCIAL_TAGS) expect(metaContent(threads, tag), tag).toBeTruthy();
    expect(metaContent(threads, "description")).toBe(
      "A thread is one piece of work: a task, the agents doing it, its own git branch and its own history.",
    );
    expect(canonical(threads)).toBe(`${SITE_URL}/docs/concepts/threads/`);
    expect(metaContent(threads, "og:image")).toBe(`${SITE_URL}/og-docs.png`);
  });

  it("keep every docs description plain and short", () => {
    for (const page of PAGES) {
      const { description } = docsPage(page.slug, markdownFor(page.slug)!);
      expect(description.length, page.slug).toBeLessThanOrEqual(160);
      expect(description, page.slug).not.toMatch(/[*`[\]#]/);
    }
  });

  it("keep the 404 page out of search", () => {
    const head = headTags(NOT_FOUND_PAGE);
    expect(metaContent(head, "robots")).toBe("noindex");
    expect(canonical(head)).toBeUndefined();
    expect(metaContent(head, "og:url")).toBeUndefined();
  });

  it("point at cards that exist, at the size the tags give", () => {
    expect(SITE_URL).toMatch(/^https:\/\/[^/]+/);
    for (const card of Object.values(CARDS)) expect(pngSize(card.path), card.path).toEqual(CARD_SIZE);
    const icons = [...readFileSync(site("index.html"), "utf8").matchAll(/<link rel="[^"]+" href="(\/[^"]+)"/g)].map((match) => match[1]);
    expect(icons).toEqual(["/favicon.ico", "/apple-touch-icon.png", "/site.webmanifest"]);
    for (const icon of icons) expect(() => readFileSync(site(`public${icon}`)), icon).not.toThrow();
  });
});

describe("sitemap and robots.txt", () => {
  it("list the landing page and every docs page", () => {
    const pages = [landingPage("1.2.3"), ...PAGES.map((page) => docsPage(page.slug, markdownFor(page.slug)!)), NOT_FOUND_PAGE];
    const urls = [...sitemap(pages).matchAll(/<loc>([^<]+)<\/loc>/g)].map((match) => match[1]);
    expect(urls).toEqual([`${SITE_URL}/`, ...PAGES.map((page) => `${SITE_URL}${pathOf(page.slug)}/`)]);
    expect(robotsTxt()).toContain(`Sitemap: ${SITE_URL}/sitemap.xml`);
  });
});
