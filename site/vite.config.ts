// The landing page: a static site, separate from the app's build. It shares the pure brand
// modules in src/features/brand (palette, dithering, scenes) so its art matches the app's.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, URL } from "node:url";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { PAGES, pathOf } from "./src/docs/routes.ts";

const outDir = fileURLToPath(new URL("./dist", import.meta.url));
/** The app's version, from the one place it lives, so the download links follow releases. */
const version: string = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")).version;

/**
 * The docs route on the client, so a static host has to answer /docs/multiplayer/relays with the
 * app. Rather than rely on a host's rewrite rules, write the page there: a copy of index.html for
 * every docs page (with its own title), and 404.html for anything else.
 */
function docsPages(): Plugin {
  return {
    name: "muon-docs-pages",
    apply: "build",
    closeBundle() {
      const index = readFileSync(join(outDir, "index.html"), "utf8");
      for (const page of PAGES) {
        const title = page.slug ? `${page.title} · Muon docs` : "Muon docs";
        const file = join(outDir, pathOf(page.slug), "index.html");
        mkdirSync(dirname(file), { recursive: true });
        writeFileSync(file, index.replace(/<title>[^<]*<\/title>/, `<title>${title}</title>`));
      }
      writeFileSync(join(outDir, "404.html"), index);
    },
  };
}

export default defineConfig({
  root: fileURLToPath(new URL(".", import.meta.url)),
  plugins: [react(), tailwindcss(), docsPages()],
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
