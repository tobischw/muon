import { useEffect, useState, useSyncExternalStore, type RefObject } from "react";
import { STILL_SECONDS } from "./timeline";

const TICK_MS = 250;
/** A throttled background tab ticks rarely; the shot resumes where it was instead of leaping ahead. */
const MAX_STEP_MS = 1000;
const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/**
 * Seconds of shot time: it advances only while `ref` is on screen. With reduced motion it
 * stays on one representative frame.
 */
export function useShotClock(ref: RefObject<HTMLElement | null>, startAt: number): number {
  const reduced = usePrefersReducedMotion();
  const [seconds, setSeconds] = useState(startAt);

  useEffect(() => {
    const el = ref.current;
    if (reduced || !el) return;
    let timer: ReturnType<typeof setInterval> | undefined;
    let last = 0;
    const tick = () => {
      const now = performance.now();
      const step = Math.min(now - last, MAX_STEP_MS);
      last = now;
      setSeconds((s) => s + step / 1000);
    };
    const observer = new IntersectionObserver(([entry]) => {
      clearInterval(timer);
      timer = undefined;
      if (!entry.isIntersecting) return;
      last = performance.now();
      timer = setInterval(tick, TICK_MS);
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
      clearInterval(timer);
    };
  }, [ref, reduced]);

  return reduced ? STILL_SECONDS : seconds;
}

function usePrefersReducedMotion(): boolean {
  return useSyncExternalStore(
    (onChange) => {
      const media = window.matchMedia(REDUCED_MOTION);
      media.addEventListener("change", onChange);
      return () => media.removeEventListener("change", onChange);
    },
    () => window.matchMedia(REDUCED_MOTION).matches,
    () => false,
  );
}
