import { useLayoutEffect, useState, type RefObject } from "react";

export interface TranscriptGeometry {
  /** Each item's anchor (its top, or the middle of short rows) in content pixels, by item key. */
  offsets: ReadonlyMap<string, number>;
  /** Height of the content itself, which is less than scrollHeight while it doesn't fill the view. */
  contentHeight: number;
  scrollHeight: number;
  clientHeight: number;
}

const EMPTY: TranscriptGeometry = { offsets: new Map(), contentHeight: 0, scrollHeight: 0, clientHeight: 0 };

/**
 * Measures where each transcript item sits inside the scroll container. Re-measures when the
 * container or its content resizes (streaming, expanding cards) and when `version` changes.
 */
export function useTranscriptGeometry(scrollRef: RefObject<HTMLElement | null>, version: unknown): TranscriptGeometry {
  const [geometry, setGeometry] = useState(EMPTY);

  useLayoutEffect(() => {
    const container = scrollRef.current;
    if (!container) return;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const base = container.getBoundingClientRect().top - container.scrollTop;
      const offsets = new Map<string, number>();
      for (const el of container.querySelectorAll<HTMLElement>("[data-item-key]")) {
        const rect = el.getBoundingClientRect();
        offsets.set(el.dataset.itemKey!, rect.top - base + Math.min(rect.height / 2, 12));
      }
      const contentHeight = container.firstElementChild?.getBoundingClientRect().height ?? 0;
      setGeometry({ offsets, contentHeight, scrollHeight: container.scrollHeight, clientHeight: container.clientHeight });
    };
    const schedule = () => {
      if (!frame) frame = requestAnimationFrame(measure);
    };
    measure();
    const observer = new ResizeObserver(schedule);
    observer.observe(container);
    if (container.firstElementChild) observer.observe(container.firstElementChild);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [scrollRef, version]);

  return geometry;
}

/** The container's scrollTop, updated at most once per frame. */
export function useScrollTop(scrollRef: RefObject<HTMLElement | null>): number {
  const [scrollTop, setScrollTop] = useState(0);
  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    let frame = 0;
    const update = () => {
      frame = 0;
      setScrollTop(el.scrollTop);
    };
    const onScroll = () => {
      if (!frame) frame = requestAnimationFrame(update);
    };
    update();
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      el.removeEventListener("scroll", onScroll);
      cancelAnimationFrame(frame);
    };
  }, [scrollRef]);
  return scrollTop;
}
