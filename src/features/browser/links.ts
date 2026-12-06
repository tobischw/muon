// Where a link opens: a browser tab in Muon, or the system's browser (or mail app, and so on).

/** The `links.openIn` setting. */
export type LinksOpenIn = "muon" | "browser";

export type LinkTarget = "muon" | "system";

/**
 * Where `url` opens, or null when it isn't a URL at all (a relative link in a transcript). Web
 * pages follow the setting, except that ⌘-click always opens the system browser; other schemes
 * (mailto:, tel:, file:…) always go to the system. Pure.
 */
export function linkTarget(url: string, openIn: LinksOpenIn, metaKey = false): LinkTarget | null {
  let scheme: string;
  try {
    scheme = new URL(url).protocol;
  } catch {
    return null;
  }
  if (scheme !== "http:" && scheme !== "https:") return "system";
  return metaKey || openIn === "browser" ? "system" : "muon";
}

/** The setting's value, read leniently: anything unknown means the default. */
export function linksOpenIn(value: unknown): LinksOpenIn {
  return value === "browser" ? "browser" : "muon";
}
