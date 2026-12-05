// A dev-only page that renders the threads sidebar (and a few chat pieces) from fixtures, so UI
// changes can be looked at and screenshotted without the app. Never part of `pnpm build`.
import { fileURLToPath, URL } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));

export default defineConfig({
  root: here("."),
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@tauri-apps/api/core": here("./tauri-stub.ts"),
      "@tauri-apps/api/event": here("./tauri-stub.ts"),
      "@": here("../../src"),
    },
  },
  server: { port: 1430 },
});
