// A small client-side router: the landing page and the docs are one app, switched on the path.
// Links within the site go through `navigate`, so moving between docs pages doesn't reload.
import { useSyncExternalStore, type MouseEvent } from "react";

const listeners = new Set<() => void>();

function subscribe(onChange: () => void) {
  listeners.add(onChange);
  window.addEventListener("popstate", onChange);
  return () => {
    listeners.delete(onChange);
    window.removeEventListener("popstate", onChange);
  };
}

/** The current path, without a trailing slash (except the root). */
export function usePath(): string {
  return useSyncExternalStore(subscribe, () => trimSlash(window.location.pathname));
}

export function trimSlash(path: string): string {
  return path.length > 1 && path.endsWith("/") ? path.slice(0, -1) : path;
}

/** Goes to `href` (a path, optionally with a #hash) without reloading the page. */
export function navigate(href: string) {
  const url = new URL(href, window.location.href);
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

/** Whether a click on a link to `href` should be handled by `navigate` rather than the browser. */
export function isInternal(href: string | undefined): href is string {
  return !!href && href.startsWith("/") && !href.startsWith("//");
}

/** An onClick for links: plain left clicks on internal links navigate in place. */
export function linkClick(href: string | undefined) {
  return (event: MouseEvent) => {
    if (!isInternal(href) || event.defaultPrevented || event.button !== 0) return;
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    navigate(href);
  };
}
