// A small client-side router: the landing page and the docs are one app, switched on the path.
// Links within the site go through `navigate`, so moving between docs pages doesn't reload.
// The app works in site paths ("/docs/x"); the base the site is served under ("/muon/") is added
// to the addresses links point at and stripped from the one the browser shows.
import { useSyncExternalStore, type MouseEvent } from "react";
import { stripBase, withBase } from "./urls";

/** Vite's `base` (MUON_SITE_BASE): "/" at a domain root, "/muon/" as a GitHub project page. */
const BASE = import.meta.env.BASE_URL;

const listeners = new Set<() => void>();

function subscribe(onChange: () => void) {
  listeners.add(onChange);
  window.addEventListener("popstate", onChange);
  return () => {
    listeners.delete(onChange);
    window.removeEventListener("popstate", onChange);
  };
}

/** The current site path, without the base or a trailing slash (except the root). */
export function usePath(): string {
  return useSyncExternalStore(subscribe, () => trimSlash(stripBase(window.location.pathname, BASE)));
}

export function trimSlash(path: string): string {
  return path.length > 1 && path.endsWith("/") ? path.slice(0, -1) : path;
}

/** Goes to `href` (a site path, optionally with a #hash) without reloading the page. */
export function navigate(href: string) {
  const url = new URL(withBase(href, BASE), window.location.href);
  const samePage = trimSlash(url.pathname) === trimSlash(window.location.pathname);
  window.history.pushState(null, "", url.pathname + url.hash);
  listeners.forEach((listener) => listener());
  // Scroll after React has rendered the new page.
  requestAnimationFrame(() => {
    const target = url.hash ? document.getElementById(decodeURIComponent(url.hash.slice(1))) : null;
    if (target) target.scrollIntoView({ behavior: samePage ? "smooth" : "auto" });
    else if (!samePage || !url.hash) window.scrollTo(0, 0);
  });
}

/** Whether `href` is a site path, which `navigate` handles rather than the browser. */
export function isInternal(href: string | undefined): href is string {
  return !!href && href.startsWith("/") && !href.startsWith("//");
}

/** Where `href` points: a site path under the base; anything else (another site, a #hash) as it is. */
export function addressOf(href: string | undefined): string | undefined {
  return isInternal(href) ? withBase(href, BASE) : href;
}

/** A link's href and onClick: plain left clicks on internal links navigate in place. */
export function linkTo(href: string | undefined) {
  return { href: addressOf(href), onClick: linkClick(href) };
}

function linkClick(href: string | undefined) {
  return (event: MouseEvent) => {
    if (!isInternal(href) || event.defaultPrevented || event.button !== 0) return;
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    navigate(href);
  };
}
