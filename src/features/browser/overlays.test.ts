// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { intersects, isCovered, isOverlay, NO_OCCLUSION, overlayBoxes, watchOverlays, type Occlusion } from "./overlays";

const PAGE = { x: 100, y: 100, width: 400, height: 300 };

function el(html: string, box = { left: 0, top: 0, width: 50, height: 50 }): HTMLElement {
  const wrapper = document.createElement("div");
  wrapper.innerHTML = html;
  const node = wrapper.firstElementChild as HTMLElement;
  node.getBoundingClientRect = () => ({ ...box, x: box.left, y: box.top, right: box.left + box.width, bottom: box.top + box.height, toJSON: () => null });
  document.body.append(node);
  return node;
}

afterEach(() => {
  document.body.innerHTML = "";
  vi.useRealTimers();
});

describe("isOverlay", () => {
  it("knows menus, dialogs, backdrops and toasts", () => {
    expect(isOverlay(el("<div data-radix-popper-content-wrapper><div role=menu></div></div>"))).toBe(true);
    expect(isOverlay(el('<div role="dialog"></div>'))).toBe(true);
    expect(isOverlay(el('<div role="alertdialog"></div>'))).toBe(true);
    expect(isOverlay(el('<div data-slot="dialog-overlay"></div>'))).toBe(true);
    expect(isOverlay(el("<li data-sonner-toast></li>"))).toBe(true);
  });

  it("leaves tooltips and ordinary elements alone", () => {
    expect(isOverlay(el('<div data-radix-popper-content-wrapper><div role="tooltip"></div></div>'))).toBe(false);
    expect(isOverlay(el('<div data-slot="button"></div>'))).toBe(false);
    expect(isOverlay(el("<div></div>"))).toBe(false);
  });
});

describe("overlayBoxes and isCovered", () => {
  it("measures the overlays that take up space", () => {
    el('<div role="dialog"></div>', { left: 10, top: 20, width: 30, height: 40 });
    el('<div role="dialog"></div>', { left: 0, top: 0, width: 0, height: 0 });
    expect(overlayBoxes(document)).toEqual([{ x: 10, y: 20, width: 30, height: 40 }]);
  });

  it("hides a page only under an overlay, or during a drag", () => {
    const over: Occlusion = { boxes: [{ x: 450, y: 350, width: 100, height: 100 }], dragging: false };
    const beside: Occlusion = { boxes: [{ x: 0, y: 0, width: 100, height: 100 }], dragging: false };
    expect(isCovered(PAGE, over)).toBe(true);
    expect(isCovered(PAGE, beside)).toBe(false);
    expect(isCovered(PAGE, NO_OCCLUSION)).toBe(false);
    expect(isCovered(PAGE, { boxes: [], dragging: true })).toBe(true);
  });

  it("treats touching edges as apart", () => {
    expect(intersects(PAGE, { x: 500, y: 100, width: 10, height: 10 })).toBe(false);
    expect(intersects(PAGE, { x: 499, y: 100, width: 10, height: 10 })).toBe(true);
  });
});

describe("watchOverlays", () => {
  it("reports overlays as they open and close", async () => {
    const seen: Occlusion[] = [];
    const stop = watchOverlays((o) => seen.push(o));
    const dialog = el('<div role="dialog"></div>', { left: 1, top: 2, width: 3, height: 4 });
    await vi.waitFor(() => expect(seen.at(-1)?.boxes).toHaveLength(1));
    dialog.remove();
    await vi.waitFor(() => expect(seen.at(-1)?.boxes).toHaveLength(0));
    stop();
  });

  it("reports drags at once and their end on the next mouse event", () => {
    const seen: Occlusion[] = [];
    const stop = watchOverlays((o) => seen.push(o));
    window.dispatchEvent(new Event("dragstart"));
    expect(seen.at(-1)?.dragging).toBe(true);
    window.dispatchEvent(new Event("mousemove"));
    expect(seen.at(-1)?.dragging).toBe(false);
    window.dispatchEvent(new Event("dragstart"));
    window.dispatchEvent(new Event("drop"));
    expect(seen.at(-1)?.dragging).toBe(false);
    stop();
  });
});
