// Loads of one thing, one at a time: a view that refreshes on every change never has more than
// one load in flight, however fast the changes come.
import type { Load } from "./use-load";

export interface SerialLoads {
  /** Load now, or once more after the load that's running, however often it's asked meanwhile. */
  request: () => void;
  /** No more loads, and results still coming are dropped. */
  stop: () => void;
}

export function serialLoads<T>(load: () => Promise<T>, settle: (state: Load<T>) => void): SerialLoads {
  let running = false;
  let again = false;
  let stopped = false;

  const run = () => {
    running = true;
    again = false;
    Promise.resolve()
      .then(load)
      .then(
        (data) => !stopped && settle({ status: "ready", data }),
        (err: unknown) => !stopped && settle({ status: "error", error: String(err) }),
      )
      .finally(() => {
        running = false;
        if (again && !stopped) run();
      });
  };

  return {
    request: () => {
      if (stopped) return;
      if (running) again = true;
      else run();
    },
    stop: () => {
      stopped = true;
    },
  };
}
