// The landing page: a static site, separate from the app's build. It shares the pure brand
// modules in src/features/brand (palette, dithering, scenes) so its art matches the app's.
import { fileURLToPath, URL } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  root: fileURLToPath(new URL(".", import.meta.url)),
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@site": fileURLToPath(new URL("./src", import.meta.url)),
      "@brand": fileURLToPath(new URL("../src/features/brand", import.meta.url)),
    },
  },
  server: { port: 1430, strictPort: true },
  build: { outDir: "dist", emptyOutDir: true },
});
