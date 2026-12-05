// Pointer handling for the whole rail: it scrolls like a scrollbar you can grab anywhere.
import { useRef, useState, type PointerEvent, type RefObject } from "react";
import { scrollPerTrackPixel, scrollTopFor, type Band } from "./layout";

/** How far the pointer moves before a press on a mark becomes a drag instead of a click. */
const DRAG_SLOP = 3;

interface Gesture {
  pointerId: number;
  startY: number;
  startScroll: number;
  trackTop: number;
  /** Started on the band: it moves with the pointer, keeping the grab point. */
  onBand: boolean;
  /** Started on a mark: a click selects it, unless it turns into a drag. */
  marker: number | null;
  moved: boolean;
}

interface RailDragOptions {
  scrollRef: RefObject<HTMLElement | null>;
  band: Band | null;
  trackHeight: number;
  onSelectMarker: (index: number) => void;
}

/**
 * Press and drag anywhere on the rail to scroll; there's no small thumb to aim for.
 * - On the band: drags it, keeping the grab point.
 * - On empty rail: jumps there, then follows the pointer.
 * - On a mark: a click jumps to the mark; moving past a few pixels drags instead.
 * Marks carry `data-marker={index}`.
 */
export function useRailDrag({ scrollRef, band, trackHeight, onSelectMarker }: RailDragOptions) {
  const gesture = useRef<Gesture | null>(null);
  const [dragging, setDragging] = useState(false);

  const followPointer = (el: HTMLElement, clientY: number, g: Gesture) => {
    el.scrollTop = scrollTopFor(clientY - g.trackTop, el.clientHeight, el.scrollHeight, trackHeight);
  };

  const onPointerDown = (e: PointerEvent<HTMLElement>) => {
    const el = scrollRef.current;
    if (e.button !== 0 || !el) return;
    // A press on the rail never starts (or extends) a text selection in the chat.
    e.preventDefault();
    window.getSelection()?.removeAllRanges();
    e.currentTarget.setPointerCapture(e.pointerId);

    const trackTop = e.currentTarget.getBoundingClientRect().top;
    const y = e.clientY - trackTop;
    const markerAttr = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-marker]")?.dataset.marker : undefined;
    const g: Gesture = {
      pointerId: e.pointerId,
      startY: e.clientY,
      startScroll: el.scrollTop,
      trackTop,
      onBand: band !== null && y >= band.top && y <= band.top + band.height,
      marker: markerAttr === undefined ? null : Number(markerAttr),
      moved: false,
    };
    gesture.current = g;
    if (!g.onBand && g.marker === null) {
      followPointer(el, e.clientY, g);
      setDragging(true);
    }
  };

  const onPointerMove = (e: PointerEvent<HTMLElement>) => {
    const g = gesture.current;
    const el = scrollRef.current;
    if (!g || !el || e.pointerId !== g.pointerId) return;
    const dy = e.clientY - g.startY;
    if (!g.moved && Math.abs(dy) < DRAG_SLOP && (g.onBand || g.marker !== null)) return;
    g.moved = true;
    setDragging(true);
    if (g.onBand) el.scrollTop = g.startScroll + dy * scrollPerTrackPixel(el.scrollHeight, trackHeight);
    else followPointer(el, e.clientY, g);
  };

  const end = (e: PointerEvent<HTMLElement>) => {
    const g = gesture.current;
    if (!g || e.pointerId !== g.pointerId) return;
    gesture.current = null;
    setDragging(false);
    if (e.type === "pointerup" && !g.moved && g.marker !== null && !g.onBand) onSelectMarker(g.marker);
  };

  return { dragging, handlers: { onPointerDown, onPointerMove, onPointerUp: end, onPointerCancel: end } };
}
