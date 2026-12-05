import type { AgentId } from "@/lib/protocol";

/**
 * Where a preview frame loads an agent-written HTML file: the `muon-preview` scheme
 * (src-tauri/src/preview_scheme.rs), whose CSP lets the page run inline code but reach no
 * network. A `srcdoc` frame would inherit the app's CSP instead. `version` reloads it.
 */
export function htmlPreviewUrl(agentId: AgentId, path: string, version: number, windows = isWindows()): string {
  // WebView2 only routes custom schemes through `http://<scheme>.localhost`.
  const origin = windows ? "http://muon-preview.localhost" : "muon-preview://localhost";
  return `${origin}/${encodeURIComponent(agentId)}/${encodeURIComponent(path)}?v=${version}`;
}

function isWindows(): boolean {
  return typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
}
