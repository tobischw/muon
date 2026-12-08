// The landing page: a static site, separate from the app's build. It shares the pure brand
// modules in src/features/brand (palette, dithering, scenes) so its art matches the app's.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath, URL } from "node:url";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { markdownFiles, PAGES } from "./src/docs/routes.ts";
import { docsPage, landingPage, NOT_FOUND_PAGE, robotsTxt, sitemap, withHead } from "./src/seo.ts";

const outDir = fileURLToPath(new URL("./dist", import.meta.url));
const docsDir = fileURLToPath(new URL("./src/docs", import.meta.url));
/** The app's version, from the one place it lives, so the download links follow releases. */
const version: string = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")).version;

/**
 * The site routes on the client, but crawlers and link previews read only the HTML. So every page
 * gets its own copy of index.html, with its title, description and social card in the head
 * (src/seo.ts). That also lets any static host answer deep links like /docs/multiplayer/relays
 * without rewrite rules. Then 404.html for anything else, and a sitemap and robots.txt.
 */
function staticPages(): Plugin {
  return {
    name: "muon-static-pages",
    apply: "build",
    closeBundle() {
      const template = readFileSync(join(outDir, "index.html"), "utf8");
      const pages = [landingPage(version), ...PAGES.map((page) => docsPage(page.slug, readMarkdown(page.slug)))];
      for (const page of pages) {
        const dir = join(outDir, page.path!);
        mkdirSync(dir, { recursive: true });
        writeFileSync(join(dir, "index.html"), withHead(template, page));
      }
      writeFileSync(join(outDir, "404.html"), withHead(template, NOT_FOUND_PAGE));
      writeFileSync(join(outDir, "sitemap.xml"), sitemap(pages));
      writeFileSync(join(outDir, "robots.txt"), robotsTxt());
    },
  };
}

function readMarkdown(slug: string): string {
  const file = markdownFiles(slug)
    .map((name) => join(docsDir, name))
    .find(existsSync);
  if (!file) throw new Error(`No markdown for the docs page "${slug}"`);
  return readFileSync(file, "utf8");
}

export default defineConfig({
  root: fileURLToPath(new URL(".", import.meta.url)),
  plugins: [react(), tailwindcss(), staticPages()],
  define: { __MUON_VERSION__: JSON.stringify(version) },
  resolve: {
    alias: {
      "@site": fileURLToPath(new URL("./src", import.meta.url)),
      "@brand": fileURLToPath(new URL("../src/features/brand", import.meta.url)),
    },
  },
  server: { port: 1430, strictPort: true },
  build: { outDir, emptyOutDir: true },
});
