// Shows a menu or tooltip above everything else (the popover top layer, where supported) and
// positions it next to its anchor.
import { place, type Align, type Side } from "./placement";

const hasPopover = typeof HTMLElement !== "undefined" && "showPopover" in HTMLElement.prototype;

/** Prepares an element to float: hidden until shown. */
export function makeFloating(el: HTMLElement): void {
  if (hasPopover) el.popover = "manual";
  else el.hidden = true;
  Object.assign(el.style, { position: "fixed", margin: "0", inset: "auto" });
}

export function isShown(el: HTMLElement): boolean {
  return hasPopover ? el.matches(":popover-open") : !el.hidden;
}

export function showFloating(el: HTMLElement, anchor: Element, side: Side, align: Align): void {
  if (!isShown(el)) {
    if (hasPopover) el.showPopover();
    else el.hidden = false;
  }
  const at = place(anchor.getBoundingClientRect(), el.getBoundingClientRect(), { width: innerWidth, height: innerHeight }, side, align);
  el.style.top = `${at.top}px`;
  el.style.left = `${at.left}px`;
  el.dataset.side = at.side;
}

export function hideFloating(el: HTMLElement): void {
  if (!isShown(el)) return;
  if (hasPopover) el.hidePopover();
  else el.hidden = true;
}
