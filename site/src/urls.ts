// Where the site and the app's downloads live. Free of Vite globals, so the build (vite.config.ts)
// and tools/brand can import it as well as the page.

const env = globalThis.process?.env;

/**
 * Where the site is published, without a trailing slash. Every absolute URL (canonical addresses,
 * social cards, the sitemap) derives from it. Set MUON_SITE_URL when building to publish elsewhere;
 * only the build reads it, since the tags that need it are written into the static HTML.
 */
export const SITE_URL = (env?.MUON_SITE_URL || "https://tobischw.github.io/muon").replace(/\/+$/, "");

/**
 * The path the site is served under, with a slash at each end: "/" at a domain root, "/muon/" as a
 * GitHub project page. Set MUON_SITE_BASE when building; it becomes Vite's `base`, so the page reads
 * it as import.meta.env.BASE_URL rather than from here.
 */
export const SITE_BASE = normalizeBase(env?.MUON_SITE_BASE || "/");

/** Whether the build was told where it's published. A plain local build keeps the defaults. */
export const PUBLISHING = !!(env?.MUON_SITE_BASE || env?.MUON_SITE_URL);

const REPO_URL = "https://github.com/tobischw/muon";

/** `base` with exactly one slash at each end ("muon" → "/muon/", "" → "/"). */
export function normalizeBase(base: string): string {
  const trimmed = base.replace(/^\/+|\/+$/g, "");
  return trimmed ? `/${trimmed}/` : "/";
}

/**
 * Throws unless `siteUrl` ends in `base`. The canonical addresses come from the one and the pages are
 * served under the other, so a mismatch would point search engines at pages that don't exist.
 */
export function checkBase(siteUrl: string, base: string): void {
  const path = normalizeBase(new URL(siteUrl).pathname);
  if (path !== base) throw new Error(`MUON_SITE_URL (${siteUrl}) is served under ${path}, but MUON_SITE_BASE is ${base}`);
}

/** The address a site path ("/docs/x") is served at under `base` ("/muon/docs/x"). */
export function withBase(path: string, base: string): string {
  return `${base}${path.replace(/^\//, "")}`;
}

/** The site path an address under `base` names: the inverse of `withBase`. Other addresses come back as they are. */
export function stripBase(pathname: string, base: string): string {
  if (pathname === base.slice(0, -1)) return "/";
  return pathname.startsWith(base) ? `/${pathname.slice(base.length)}` : pathname;
}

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
