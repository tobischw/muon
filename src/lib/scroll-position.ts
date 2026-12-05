/** Within this distance of the bottom, the view follows new content. */
export const PINNED_PX = 48;

export type ScrollPosition = { pinned: true } | { pinned: false; scrollTop: number };

const DEFAULT_POSITION: ScrollPosition = { pinned: true };

/** Saved scroll position for each scope, kept in memory across tab and panel switches. */
const remembered = new Map<string, ScrollPosition>();

/** Computes whether a container is docked at the bottom or held at a scroll offset. */
export function scrollPositionOf(scrollTop: number, bottom: number): ScrollPosition {
  if (bottom - scrollTop < PINNED_PX) return { pinned: true };
  return { pinned: false, scrollTop: Math.max(0, scrollTop) };
}

/** Returns the scrollTop to apply when restoring `position` into a container of height `bottom`. */
export function targetScrollTop(position: ScrollPosition, bottom: number): number {
  const max = Math.max(0, bottom);
  return position.pinned ? max : Math.min(Math.max(0, position.scrollTop), max);
}

/**
 * True when the browser silently reset `scrollTop` to 0 (for example, after a hidden panel
 * was detached from the DOM and attached again) while the container had scrolled down before.
 */
export function wasScrollReset(currentScrollTop: number, lastScrollTop: number, bottom: number): boolean {
  return bottom > 0 && currentScrollTop === 0 && lastScrollTop > 0;
}

/** Saves `position` for `scope`. */
export function rememberScrollPosition(scope: string, position: ScrollPosition): void {
  remembered.set(scope, position);
}

/** Returns the saved position for `scope`, or docked at the bottom when none is saved. */
export function recallScrollPosition(scope: string | undefined): ScrollPosition {
  if (scope === undefined) return DEFAULT_POSITION;
  return remembered.get(scope) ?? DEFAULT_POSITION;
}

/** Clears saved positions. For tests. */
export function clearScrollPositions(): void {
  remembered.clear();
}
