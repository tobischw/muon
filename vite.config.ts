import { fileURLToPath, URL } from "node:url";
import process from "node:process";
import { configDefaults } from "vitest/config";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { protocolFingerprintPlugin } from "./vite/protocol-fingerprint.ts";

const host = process.env.TAURI_DEV_HOST;
// `pnpm dev:steady`: no hot reload, so edits (often an agent's, half done) never refresh the
// running app. Files are still watched, so ⌘R loads the latest code when you choose.
const steady = process.env.MUON_STEADY === "1";

export default defineConfig({
  // `virtual:muon-protocol`: the wire types' fingerprint, checked against the running engine's.
  plugins: [react(), tailwindcss(), protocolFingerprintPlugin(fileURLToPath(new URL("./crates/muon-protocol/src", import.meta.url)))],
  resolve: {
    alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) },
  },
  // Tauri: keep Rust errors visible, use a fixed port, don't watch the Rust side.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: steady ? false : host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**"] },
  },
  // A desktop app loads from disk; Monaco's lazily loaded chunks are big by nature.
  build: { chunkSizeWarningLimit: 8000 },
  test: {
    environment: "node",
    // tools/ has its own node:test suites (`pnpm test:marketplace`); target/ holds build output
    // and, at times, other checkouts of this repo.
    exclude: [...configDefaults.exclude, "tools/**", "target/**"],
    // Stylesheets load empty in tests; the dock theme is read as text by Workspace.test.tsx.
    css: { include: [/dock-theme\.css/] },
  },
});
