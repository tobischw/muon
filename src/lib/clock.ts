// One shared clock per tick interval, so a hundred "5m ago" labels share one timer. A clock runs
// only while something subscribes to it, and stops when the last subscriber leaves.

type Listener = () => void;

interface Clock {
  now: number;
  listeners: Set<Listener>;
  timer: ReturnType<typeof setInterval> | null;
}

const clocks = new Map<number, Clock>();

function clockFor(everyMs: number): Clock {
  let clock = clocks.get(everyMs);
  if (!clock) {
    clock = { now: Date.now(), listeners: new Set(), timer: null };
    clocks.set(everyMs, clock);
  }
  return clock;
}

/** Calls `listener` every `everyMs` until the returned function is called. */
export function subscribeClock(everyMs: number, listener: Listener): () => void {
  const clock = clockFor(everyMs);
  clock.listeners.add(listener);
  if (clock.timer === null) {
    clock.now = Date.now();
    clock.timer = setInterval(() => {
      clock.now = Date.now();
      for (const notify of [...clock.listeners]) notify();
    }, everyMs);
  }
  return () => {
    clock.listeners.delete(listener);
    if (clock.listeners.size > 0 || clock.timer === null) return;
    clearInterval(clock.timer);
    clock.timer = null;
  };
}

/**
 * The time as of this clock's last tick. Stable between ticks, as `useSyncExternalStore` needs.
 * A stopped clock catches up when read after a full interval, so a new label isn't stale.
 */
export function clockNow(everyMs: number): number {
  const clock = clockFor(everyMs);
  if (clock.timer === null && Date.now() - clock.now >= everyMs) clock.now = Date.now();
  return clock.now;
}

/** How many clocks are running; for tests. */
export function runningClocks(): number {
  let running = 0;
  for (const clock of clocks.values()) if (clock.timer !== null) running++;
  return running;
}
