// Builds the site as it's published, at a domain root and under a subpath (GitHub Pages serves it at
// /muon/), and checks that every address the output names is a file in it.
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { markdownFor } from "./docs/content";
import { PAGES, pathOf } from "./docs/routes";

const VITE = fileURLToPath(new URL("../../node_modules/vite/bin/vite.js", import.meta.url));
const CONFIG = fileURLToPath(new URL("../vite.config.ts", import.meta.url));

const BUILDS = [
  { base: "/", siteUrl: "https://muon.example" },
  { base: "/muon/", siteUrl: "https://example.github.io/muon" },
];

/** Every file under `dir`, as paths relative to it. */
function filesIn(dir: string): string[] {
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => join(entry.parentPath, entry.name).slice(dir.length + 1));
}

describe.each(BUILDS)("the site built for $siteUrl", ({ base, siteUrl }) => {
  let dist = "";
  let files: string[] = [];
  const read = (file: string) => readFileSync(join(dist, file), "utf8");

  beforeAll(() => {
    dist = mkdtempSync(join(tmpdir(), "muon-site-"));
    execFileSync(process.execPath, [VITE, "build", "--config", CONFIG, "--outDir", dist, "--logLevel", "error"], {
      env: { ...process.env, MUON_SITE_BASE: base, MUON_SITE_URL: siteUrl },
    });
    files = filesIn(dist);
  }, 60_000);
  afterAll(() => rmSync(dist, { recursive: true, force: true }));

  /**
   * The file a static host serves for `address`: an absolute URL on the site or a path from the
   * domain root, either under the base. A folder's address serves its index.html.
   */
  function fileFor(address: string): string | undefined {
    const url = new URL(address, siteUrl);
    if (url.origin !== new URL(siteUrl).origin || !`${url.pathname}/`.startsWith(base)) return undefined;
    let path = url.pathname.slice(base.length);
    if (path === "" || path.endsWith("/")) path += "index.html";
    else if (!/\.[a-z0-9]+$/.test(path)) path += "/index.html";
    return existsSync(join(dist, path)) ? path : undefined;
  }

  const htmlFiles = () => files.filter((file) => file.endsWith(".html"));

  it("writes a page for the landing page, every docs page and 404", () => {
    expect(htmlFiles()).toContain("index.html");
    expect(htmlFiles()).toContain("404.html");
    for (const page of PAGES) expect(fileFor(`${base}${pathOf(page.slug).slice(1)}/`), page.slug).toBeDefined();
    expect(fileFor(`${base}docs/multiplayer/relays/`)).toBe("docs/multiplayer/relays/index.html");
  });

  it("links every page's scripts, styles and icons under the base", () => {
    for (const file of htmlFiles()) {
      const addresses = [...read(file).matchAll(/(?:href|src)="([^"#]+)"/g)].map((match) => match[1]);
      expect(addresses.length, file).toBeGreaterThan(4);
      for (const address of addresses) {
        if (address.startsWith("https://")) continue; // the head's absolute URLs, checked below
        expect(address, file).toMatch(new RegExp(`^${base}`));
        expect(fileFor(address), `${file}: ${address}`).toBeDefined();
      }
    }
  });

  it("gives every head URL an address that serves a file", () => {
    for (const file of htmlFiles()) {
      const urls = [...read(file).matchAll(/https?:\/\/[^"\s\\]+/g)].map((match) => match[0]).filter((url) => url.startsWith(siteUrl));
      // The 404 page has no address of its own, only its card.
      expect(urls.length, file).toBeGreaterThanOrEqual(file === "404.html" ? 2 : 4);
      for (const url of urls) expect(fileFor(url), `${file}: ${url}`).toBeDefined();
    }
    const canonical = read("docs/multiplayer/relays/index.html").match(/<link rel="canonical" href="([^"]*)"/)?.[1];
    expect(canonical).toBe(`${siteUrl}/docs/multiplayer/relays/`);
  });

  it("lists only pages that exist in the sitemap, and points robots.txt at it", () => {
    const urls = [...read("sitemap.xml").matchAll(/<loc>([^<]+)<\/loc>/g)].map((match) => match[1]);
    expect(urls).toHaveLength(PAGES.length + 1);
    for (const url of urls) expect(fileFor(url), url).toBeDefined();
    const sitemapUrl = read("robots.txt").match(/^Sitemap: (.+)$/m)?.[1];
    expect(sitemapUrl).toBe(`${siteUrl}/sitemap.xml`);
    expect(fileFor(sitemapUrl!)).toBe("sitemap.xml");
  });

  it("bundles screenshots, fonts and chunks under the base", () => {
    const code = files.filter((file) => /\.(js|css)$/.test(file)).map(read).join("\n");
    const assets = [...code.matchAll(/\/[\w/-]*assets\/[\w.-]+\.(?:png|woff2?|js|css)/g)].map((match) => match[0]);
    expect(assets.some((asset) => asset.endsWith(".png"))).toBe(true);
    for (const asset of assets) {
      expect(asset).toMatch(new RegExp(`^${base}assets/`));
      expect(fileFor(asset), asset).toBeDefined();
    }
  });

  it("names the manifest's icons and start page relative to it", () => {
    const manifestUrl = new URL(`${base}site.webmanifest`, siteUrl);
    const manifest = JSON.parse(read("site.webmanifest")) as { start_url: string; icons: { src: string }[] };
    expect(fileFor(new URL(manifest.start_url, manifestUrl).href)).toBe("index.html");
    for (const icon of manifest.icons) expect(fileFor(new URL(icon.src, manifestUrl).href), icon.src).toBeDefined();
  });

  it("serves every page the docs link to", () => {
    for (const page of PAGES) {
      const links = [...markdownFor(page.slug)!.matchAll(/\]\((\/[^)\s#]*)/g)].map((match) => match[1]);
      for (const link of links) expect(fileFor(`${base}${link.slice(1)}`), `${page.slug}: ${link}`).toBeDefined();
    }
  });
});
