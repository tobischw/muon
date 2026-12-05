import { useContext, useLayoutEffect, useRef } from "react";
import { PanelVisibilityContext } from "@/lib/panel-visibility";
import { bottomOf, ScrollGlide } from "@/lib/scroll-glide";
import {
  recallScrollPosition,
  rememberScrollPosition,
  scrollPositionOf,
  targetScrollTop,
  wasScrollReset,
  type ScrollPosition,
} from "@/lib/scroll-position";

/**
 * After opening, content keeps growing for a moment as images, diagrams and fonts load. Until
 * then the view snaps to the bottom instead of gliding, so it opens on the latest message.
 */
const SETTLE_MS = 1500;

/**
 * Keeps a scroll container docked at the bottom as content grows, unless the user scrolled up to
 * read. New content glides into view; opening a scope or returning to a hidden tab jumps straight
 * to the bottom (when docked) or restores the last scroll offset (when scrolled up).
 */
export function useStickToBottom<T extends HTMLElement>(contentVersion: unknown, scope?: string, dockKey?: unknown) {
  const ref = useRef<T>(null);
  const subscribeVisibility = useContext(PanelVisibilityContext);
  const scopeRef = useRef(scope);
  const position = useRef<ScrollPosition>({ pinned: true });
  const glide = useRef<ScrollGlide | null>(null);
  const shownScope = useRef<{ scope: string | undefined } | null>(null);
  const settlingUntil = useRef(0);
  const hidden = useRef(false);
  const needsFirstShow = useRef(true);
  const lastScrollTop = useRef(0);
  const ignoreScrollTop = useRef<number | null>(null);

  const jumpTo = (el: HTMLElement, top: number) => {
    glide.current?.stop();
    el.scrollTop = top;
    const actual = el.scrollTop;
    lastScrollTop.current = actual;
    ignoreScrollTop.current = actual;
  };

  const restore = (el: HTMLElement) => {
    if (needsFirstShow.current) {
      needsFirstShow.current = false;
      settlingUntil.current = performance.now() + SETTLE_MS;
    }
    jumpTo(el, targetScrollTop(position.current, bottomOf(el)));
  };

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const current = new ScrollGlide(el);
    glide.current = current;

    const onScroll = () => {
      if (!isVisible(el)) return;
      lastScrollTop.current = el.scrollTop;
      if (ignoreScrollTop.current !== null && Math.abs(el.scrollTop - ignoreScrollTop.current) < 1) {
        ignoreScrollTop.current = null;
        return;
      }
      ignoreScrollTop.current = null;
      if (current.running && current.owns(el.scrollTop)) return;
      current.stop();
      const next = scrollPositionOf(el.scrollTop, bottomOf(el));
      position.current = next;
      if (scopeRef.current !== undefined) rememberScrollPosition(scopeRef.current, next);
    };

    const onResize = () => {
      if (!isVisible(el)) {
        current.stop();
        hidden.current = true;
        return;
      }
      const bottom = bottomOf(el);
      if (hidden.current || wasScrollReset(el.scrollTop, lastScrollTop.current, bottom)) {
        hidden.current = false;
        restore(el);
        return;
      }
      if (!position.current.pinned) return;
      if (performance.now() < settlingUntil.current || reducedMotion()) {
        jumpTo(el, bottom);
      } else {
        current.start();
      }
    };

    el.addEventListener("scroll", onScroll, { passive: true });
    // Follow both container resizes (dock sash, composer) and content growth (images, diagrams).
    const resized = new ResizeObserver(onResize);
    resized.observe(el);
    if (el.firstElementChild) resized.observe(el.firstElementChild);

    // Dockview detaches a hidden panel from the DOM, which resets scrollTop to 0.
    // Restore the saved position or snap to the bottom as soon as the panel is shown again.
    const unsubscribeVisibility = subscribeVisibility?.((visible) => {
      if (!visible) {
        current.stop();
        hidden.current = true;
        return;
      }
      if (!isVisible(el)) {
        hidden.current = true;
        return;
      }
      hidden.current = false;
      restore(el);
    });

    return () => {
      current.stop();
      unsubscribeVisibility?.();
      resized.disconnect();
      el.removeEventListener("scroll", onScroll);
    };
  }, [subscribeVisibility]);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const freshScope = shownScope.current === null || shownScope.current.scope !== scope;
    shownScope.current = { scope };
    scopeRef.current = scope;
    if (freshScope) {
      position.current = recallScrollPosition(scope);
      needsFirstShow.current = true;
    }
    if (!isVisible(el)) {
      glide.current?.stop();
      hidden.current = true;
      return;
    }
    const bottom = bottomOf(el);
    if (freshScope || hidden.current || wasScrollReset(el.scrollTop, lastScrollTop.current, bottom)) {
      hidden.current = false;
      restore(el);
      return;
    }
    if (!position.current.pinned) return;
    if (reducedMotion()) {
      jumpTo(el, bottom);
    } else {
      glide.current?.start();
    }
  }, [contentVersion, scope]);

  // Something the user did that they'll want to see, like sending a message: dock at the
  // bottom again even when scrolled up to read.
  const lastDockKey = useRef(dockKey);
  useLayoutEffect(() => {
    if (Object.is(lastDockKey.current, dockKey)) return;
    lastDockKey.current = dockKey;
    const el = ref.current;
    if (!el || !isVisible(el)) return;
    position.current = { pinned: true };
    if (scopeRef.current !== undefined) rememberScrollPosition(scopeRef.current, position.current);
    if (reducedMotion()) jumpTo(el, bottomOf(el));
    else glide.current?.start();
  }, [dockKey]);

  return ref;
}

function isVisible(el: HTMLElement): boolean {
  return el.isConnected && el.clientHeight > 0;
}

function reducedMotion(): boolean {
  return window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
}
