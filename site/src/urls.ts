// Where the site and the app's downloads live. Free of Vite globals, so the build (vite.config.ts)
// and tools/brand can import it as well as the page.

/**
 * Where the site is published, without a trailing slash. Every absolute URL (canonical addresses,
 * social cards, the sitemap) derives from it. Set MUON_SITE_URL when building to publish elsewhere;
 * only the build reads it, since the tags that need it are written into the static HTML.
 */
export const SITE_URL = (globalThis.process?.env.MUON_SITE_URL || "https://tobischw.github.io/muon").replace(/\/+$/, "");

const REPO_URL = "https://github.com/tobischw/muon";

/**
 * A page's absolute address. Each page is a folder's index.html, which static hosts serve at the
 * folder's path with a trailing slash, so that is the address to point search engines at.
 */
export function pageUrl(path: string): string {
  return `${SITE_URL}${path.replace(/\/*$/, "/")}`;
}

/** A file's absolute address, like the social card's. */
export function fileUrl(path: string): string {
  return `${SITE_URL}${path}`;
}

/** That version's disk image on its GitHub release. */
export function downloadUrl(version: string): string {
  return `${REPO_URL}/releases/download/v${version}/Muon_${version}_aarch64.dmg`;
}
