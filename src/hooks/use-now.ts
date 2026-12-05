import { useCallback, useSyncExternalStore } from "react";
import { clockNow, subscribeClock } from "@/lib/clock";

/**
 * Current time, re-rendering every `everyMs` (a second by default) while `ticking` is true.
 * Every caller with the same interval shares one timer (`lib/clock.ts`).
 */
export function useNow(ticking: boolean, everyMs = 1000): number {
  const subscribe = useCallback((onTick: () => void) => (ticking ? subscribeClock(everyMs, onTick) : () => {}), [ticking, everyMs]);
  const snapshot = useCallback(() => clockNow(everyMs), [everyMs]);
  return useSyncExternalStore(subscribe, snapshot);
}
