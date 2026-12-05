// Browser-side helpers shared by ui.js and react.js. Both are served from the same folder as
// muon.css and muon.js, so siblings are found relative to the running script.

/** A file next to the running SDK script, e.g. muon.css beside ui.js. */
export function sdkUrl(file: string): string {
  return new URL(file, import.meta.url).href;
}

/** Links muon.css unless the page already has it (Muon injects it into extension frames). */
export function ensureStyles(): void {
  if (document.querySelector('link[rel="stylesheet"][href$="muon.css"]')) return;
  if (getComputedStyle(document.documentElement).getPropertyValue("--background").trim()) return;
  const link = document.createElement("link");
  link.rel = "stylesheet";
  link.href = sdkUrl("muon.css");
  document.head.prepend(link);
}

interface MuonBridge {
  muon: { ui: { openUrl(url: string): Promise<void> } };
}

/** Opens an http(s) link in the browser through Muon; frames can't navigate away themselves.
    Outside Muon (the gallery opened from disk) there is no host, so nothing happens. */
export async function openLink(href: string): Promise<void> {
  if (!/^https?:\/\//i.test(href)) return;
  try {
    const { muon } = (await import(/* @vite-ignore */ sdkUrl("muon.js"))) as MuonBridge;
    await muon.ui.openUrl(href);
  } catch {
    // No bridge here.
  }
}
