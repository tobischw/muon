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
      "@tauri-apps/api/core": here("./mock-tauri.ts"),
      "@tauri-apps/api/event": here("./mock-tauri.ts"),
      "@tauri-apps/plugin-dialog": here("./mock-tauri.ts"),
      "@tauri-apps/plugin-opener": here("./mock-tauri.ts"),
      "@tauri-apps/plugin-notification": here("./mock-tauri.ts"),
      "@tauri-apps/plugin-updater": here("./mock-tauri.ts"),
      "@tauri-apps/plugin-process": here("./mock-tauri.ts"),
      "@": here("../../../src"),
    },
  },
  server: { port: 1435 },
});
