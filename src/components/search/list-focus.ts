// Keyboard movement between a search field and its results: ↓ from the field focuses the first
// row, ↑/↓ step between rows, and ↑ from the first row goes back to the field.
import type { KeyboardEvent } from "react";
import { stepIndex } from "./search";

/** The rows under `container` that can take focus now (not inside a collapsed, inert group). */
function rows(container: Element, selector: string): HTMLElement[] {
  return [...container.querySelectorAll<HTMLElement>(selector)].filter((row) => !row.closest("[inert]"));
}

export function focusFirstRow(container: Element | null, selector: string): void {
  if (container) rows(container, selector)[0]?.focus();
}

/** A keydown handler for the results' container; `onAboveFirst` usually refocuses the field. */
export function stepRowFocus(e: KeyboardEvent<HTMLElement>, selector: string, onAboveFirst: () => void): void {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  const list = rows(e.currentTarget, selector);
  const at = list.indexOf(document.activeElement as HTMLElement);
  if (at < 0) return;
  e.preventDefault();
  const next = stepIndex(at, e.key, list.length);
  if (next < 0) onAboveFirst();
  else list[next].focus();
}
