import { scrollBehavior } from "@/lib/utils";

/**
 * The scroll offset that brings a tab fully into view in a horizontal strip, moving as
 * little as possible, or null when it's already visible.
 */
export function revealOffset(start: number, size: number, scroll: number, viewport: number): number | null {
  if (start < scroll) return start;
  if (start + size > scroll + viewport) return Math.min(start, start + size - viewport);
  return null;
}

/**
 * Scrolls a tab's strip so the tab is visible. Only the strip scrolls: `scrollIntoView`
 * would also shift clipped ancestors such as the title bar.
 */
export function revealTab(tab: HTMLElement): void {
  const strip = tab.parentElement;
  if (!strip) return;
  const tabRect = tab.getBoundingClientRect();
  const start = tabRect.left - strip.getBoundingClientRect().left - strip.clientLeft + strip.scrollLeft;
  const left = revealOffset(start, tabRect.width, strip.scrollLeft, strip.clientWidth);
  if (left !== null) strip.scrollTo({ left, behavior: scrollBehavior() });
}
