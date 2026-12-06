// What the browser's address field makes of what's typed: a web address, or a search.

/** Where searches go: no account needed, and it doesn't refuse embedded browsers. */
const SEARCH_URL = "https://duckduckgo.com/?q=";

/** Hosts typed without a scheme that mean this machine; they get http, the rest https. */
const LOCAL_HOST = /^(localhost|127\.\d+\.\d+\.\d+|0\.0\.0\.0|\[::1\])(:\d+)?([/?#]|$)/i;
/** `example.com`, `docs.rs/serde`, `192.168.1.4:8080`: a dotted host, no spaces. */
const BARE_HOST = /^[a-z0-9-]+(\.[a-z0-9-]+)+(:\d+)?([/?#]\S*)?$/i;

/**
 * The URL to load for what was typed in the address field, or null for nothing. Web addresses
 * load as typed (a missing scheme is added, `:5173` means localhost); anything else is searched
 * for, including other schemes like `file:` or `javascript:`, which the browser never opens.
 */
export function addressToUrl(input: string): string | null {
  const text = input.trim();
  if (!text) return null;
  if (/^https?:\/\//i.test(text)) return parsed(text) ?? search(text);
  if (/^about:blank$/i.test(text)) return "about:blank";
  if (/^:\d+([/?#]|$)/.test(text)) return parsed(`http://localhost${text}`) ?? search(text);
  if (LOCAL_HOST.test(text)) return parsed(`http://${text}`) ?? search(text);
  if (BARE_HOST.test(text)) return parsed(`https://${text}`) ?? search(text);
  return search(text);
}

/** What the address field shows for a page: its URL, blank for a blank page. */
export function addressOf(url: string | null | undefined): string {
  return !url || url === "about:blank" ? "" : url;
}

/** The host to name a page by before it has a title. */
export function hostOf(url: string | null | undefined): string | null {
  if (!url) return null;
  try {
    return new URL(url).host || null;
  } catch {
    return null;
  }
}

function parsed(text: string): string | null {
  try {
    return new URL(text).href;
  } catch {
    return null;
  }
}

function search(text: string): string {
  return SEARCH_URL + encodeURIComponent(text);
}
