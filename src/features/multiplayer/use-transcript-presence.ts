// A transcript's part in presence (docs/multiplayer/ux.md §6): it notes the row at the middle of its
// view once scrolling settles, for the next presence report; it goes where the person you follow
// is; and scrolling it yourself stops following.
import { useEffect, useRef, type RefObject } from "react";
import type { AgentId } from "@/lib/protocol";
import { scrollBehavior } from "@/lib/utils";
import { rowAt, rowAtMiddle, timeOf, type Place } from "@/features/chat/sideline/peers";
import { stopFollowing, useFollow } from "./follow-store";
import { noteSpot } from "./presence-store";

/** The view counts as settled this long after the last scroll. */
const SETTLE_MS = 400;

/** Keys that scroll a transcript. */
const SCROLL_KEYS = new Set(["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "]);

const rowsOf = (el: HTMLElement) => [...el.querySelectorAll<HTMLElement>("[data-item-key]")];

/** The row at the middle of `el`'s view. */
function middleRow(el: HTMLElement): string | null {
  const top = el.getBoundingClientRect().top;
  const rows = rowsOf(el).map((row) => ({ key: row.dataset.itemKey!, top: row.getBoundingClientRect().top - top }));
  return rowAtMiddle(rows, el.clientHeight / 2);
}

/** `places` are the transcript's rows; `on` while shared projects are. */
export function useTranscriptPresence(scrollRef: RefObject<HTMLElement | null>, agentId: AgentId, places: readonly Place[], on: boolean): void {
  // Read when the view settles or someone moves, not on every streamed delta.
  const placesRef = useRef(places);
  useEffect(() => {
    placesRef.current = places;
  });

  useEffect(() => {
    const el = scrollRef.current;
    if (!on || !el) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const settle = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        const row = middleRow(el);
        const at = row === null ? null : timeOf(placesRef.current, row);
        if (at !== null) noteSpot(agentId, at);
      }, SETTLE_MS);
    };
    settle();
    el.addEventListener("scroll", settle, { passive: true });
    return () => {
      clearTimeout(timer);
      el.removeEventListener("scroll", settle);
    };
  }, [scrollRef, agentId, on]);

  const go = useFollow((s) => (s.following ? s.go : null));
  const handled = useRef(0);
  useEffect(() => {
    const el = scrollRef.current;
    if (!el || !go || go.n === handled.current || go.agentId !== agentId) return;
    handled.current = go.n;
    // After layout, so a transcript that just opened has its rows.
    const frame = requestAnimationFrame(() => {
      const shown = new Set(rowsOf(el).map((row) => row.dataset.itemKey));
      const key = rowAt(placesRef.current, go.itemAt, (k) => shown.has(k));
      if (key) el.querySelector<HTMLElement>(`[data-item-key="${key}"]`)?.scrollIntoView({ block: "center", behavior: scrollBehavior() });
    });
    return () => cancelAnimationFrame(frame);
  }, [go, agentId, scrollRef]);

  const following = useFollow((s) => s.following !== null);
  useEffect(() => {
    // The frame around the transcript, so its timeline rail counts too.
    const frame = scrollRef.current?.parentElement;
    if (!following || !frame) return;
    const stop = () => void stopFollowing();
    const key = (e: KeyboardEvent) => SCROLL_KEYS.has(e.key) && stopFollowing();
    frame.addEventListener("wheel", stop, { passive: true });
    frame.addEventListener("touchmove", stop, { passive: true });
    frame.addEventListener("pointerdown", stop);
    frame.addEventListener("keydown", key);
    return () => {
      frame.removeEventListener("wheel", stop);
      frame.removeEventListener("touchmove", stop);
      frame.removeEventListener("pointerdown", stop);
      frame.removeEventListener("keydown", key);
    };
  }, [following, scrollRef]);
}
