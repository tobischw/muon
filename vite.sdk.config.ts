// The extension SDK's design system (docs/extensions-design.md §21), built into
// src-tauri/extension-sdk/ next to muon.js, which is maintained by hand there. One pass per
// output, chosen by --mode, so every file stands alone (no shared chunks):
//   css    muon.css + fonts/
//   ui     ui.js (+ ui.d.ts, gallery.html copied from src/sdk)
//   react  react.js (+ react.d.ts)
import { readFileSync } from "node:fs";
import { fileURLToPath, URL } from "node:url";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const root = (path: string) => fileURLToPath(new URL(path, import.meta.url));

interface Pass {
  entry: string;
  fileName: string;
  /** Source files copied verbatim next to the output. */
  copy?: Record<string, string>;
}

const PASSES: Record<string, Pass> = {
  css: { entry: "src/sdk/styles/muon.css", fileName: "muon" },
  ui: {
    entry: "src/sdk/ui/index.ts",
    fileName: "ui",
    copy: { "ui.d.ts": "src/sdk/ui/ui.d.ts", "gallery.html": "src/sdk/gallery.html" },
  },
  react: { entry: "src/sdk/react/index.ts", fileName: "react", copy: { "react.d.ts": "src/sdk/react/react.d.ts" } },
};

/** Emits files as they are; the SDK's hand-written declarations and the gallery. */
function copyFiles(files: Record<string, string>): Plugin {
  return {
    name: "muon-sdk-copy",
    generateBundle() {
      for (const [fileName, source] of Object.entries(files)) {
        this.emitFile({ type: "asset", fileName, source: readFileSync(root(source), "utf8") });
      }
    },
  };
}

export default defineConfig(({ mode }) => {
  const pass = PASSES[mode];
  if (!pass) throw new Error(`vite.sdk.config.ts: --mode must be one of ${Object.keys(PASSES).join(", ")}`);
  const isCss = mode === "css";
  return {
    // Relative URLs, so muon.css finds fonts/ wherever the folder is served from.
    base: "./",
    plugins: [react(), tailwindcss(), copyFiles(pass.copy ?? {})],
    resolve: { alias: { "@": root("./src") } },
    // Bundled React reads process.env.NODE_ENV; library builds don't replace it on their own.
    define: { "process.env.NODE_ENV": JSON.stringify("production") },
    publicDir: false,
    logLevel: "warn",
    build: {
      outDir: root("./src-tauri/extension-sdk"),
      // muon.js and muon.d.ts live in the same folder and aren't built here.
      emptyOutDir: false,
      sourcemap: false,
      minify: true,
      // Fonts stay files (the frame CSP allows font-src muon-ext:), never data: URLs.
      assetsInlineLimit: 0,
      reportCompressedSize: false,
      // Library mode for scripts (it keeps their exports). The stylesheet is a plain build:
      // library mode would inline the fonts as data: URLs.
      lib: isCss ? false : { entry: root(pass.entry), formats: ["es"], fileName: () => `${pass.fileName}.js` },
      rollupOptions: {
        input: isCss ? root(pass.entry) : undefined,
        output: {
          assetFileNames: (asset) => (asset.names[0]?.endsWith(".css") ? "[name][extname]" : "fonts/[name][extname]"),
          // Library mode leaves ES output's whitespace alone; these files ship as they are.
          minify: true,
        },
      },
    },
  };
});
