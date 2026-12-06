// What would be hidden behind a browser page. A page is a native view drawn above the app's
// DOM, so menus, dialogs, the palette and toasts over it would be invisible, and a dock drag
// over it would land in the page. Rather than patch every overlay, this watches the document
// for them (Radix portals, dialogs, toasts) and for drags, and the pages under them hide.

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Occlusion {
  /** Where overlays are, in viewport coordinates. */
  boxes: readonly Box[];
  /** An HTML drag (a dock tab, a file from the tree) is under way: every page hides. */
  dragging: boolean;
}

export const NO_OCCLUSION: Occlusion = { boxes: [], dragging: false };

/**
 * Overlays: Radix poppers (menus, popovers, selects), dialogs and their backdrops (the palette
 * is one), and toasts. Tooltips are left out: they come and go with the pointer and are small,
 * and hiding a page for one would flicker.
 */
const OVERLAY_SELECTOR = [
  "[data-radix-popper-content-wrapper]",
  '[role="dialog"]',
  '[role="alertdialog"]',
  '[data-slot$="-overlay"]',
  "[data-sonner-toast]",
  "dialog[open]",
].join(",");

/** How many frames to keep measuring after a change, while poppers position and animate in. */
const SETTLE_FRAMES = 4;

export function isOverlay(el: Element): boolean {
  return el.matches(OVERLAY_SELECTOR) && !el.querySelector('[role="tooltip"]') && el.getAttribute("role") !== "tooltip";
}

/** The boxes of the overlays in `root` that take up space. */
export function overlayBoxes(root: ParentNode): Box[] {
  const boxes: Box[] = [];
  for (const el of root.querySelectorAll(OVERLAY_SELECTOR)) {
    if (!isOverlay(el)) continue;
    const r = el.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) boxes.push({ x: r.left, y: r.top, width: r.width, height: r.height });
  }
  return boxes;
}

export function intersects(a: Box, b: Box): boolean {
  return a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
}

/** Whether a page at `box` must hide. */
export function isCovered(box: Box, occlusion: Occlusion): boolean {
  return occlusion.dragging || occlusion.boxes.some((o) => intersects(o, box));
}

export function sameOcclusion(a: Occlusion, b: Occlusion): boolean {
  const same = (x: Box, y: Box) => x.x === y.x && x.y === y.y && x.width === y.width && x.height === y.height;
  return a.dragging === b.dragging && a.boxes.length === b.boxes.length && a.boxes.every((box, i) => same(box, b.boxes[i]));
}

/** Calls `onChange` whenever the overlays or the drag state change. Returns a stop function. */
export function watchOverlays(onChange: (occlusion: Occlusion) => void, doc: Document = document): () => void {
  const win = doc.defaultView ?? window;
  let current = NO_OCCLUSION;
  let dragging = false;
  let framesLeft = 0;
  let frame: number | null = null;

  const measure = () => {
    frame = null;
    const next: Occlusion = { boxes: overlayBoxes(doc), dragging };
    if (!sameOcclusion(next, current)) {
      current = next;
      onChange(next);
    }
    if (--framesLeft > 0) frame = win.requestAnimationFrame(measure);
  };
  const changed = () => {
    framesLeft = SETTLE_FRAMES;
    frame ??= win.requestAnimationFrame(measure);
  };
  const setDragging = (value: boolean) => {
    if (dragging === value) return;
    dragging = value;
    // Hide at once: the drag image would otherwise pass over the page for a frame.
    if (frame !== null) win.cancelAnimationFrame(frame);
    framesLeft = SETTLE_FRAMES;
    measure();
  };

  const observer = new MutationObserver(changed);
  observer.observe(doc.body, { childList: true, subtree: true });
  const onDragStart = () => setDragging(true);
  const onDragEnd = () => setDragging(false);
  // No mouse events fire during an HTML drag, so one afterwards means it ended, even if
  // `dragend` never came (its source was removed mid-drag).
  const onMouse = () => dragging && setDragging(false);
  const listeners: [string, () => void][] = [
    ["dragstart", onDragStart],
    ["dragend", onDragEnd],
    ["drop", onDragEnd],
    ["mousemove", onMouse],
    ["mousedown", onMouse],
  ];
  for (const [type, fn] of listeners) win.addEventListener(type, fn, true);
  changed();

  return () => {
    observer.disconnect();
    for (const [type, fn] of listeners) win.removeEventListener(type, fn, true);
    if (frame !== null) win.cancelAnimationFrame(frame);
  };
}
