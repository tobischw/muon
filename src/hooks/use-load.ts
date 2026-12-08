import { useEffect, useRef, useState } from "react";
import { serialLoads, type SerialLoads } from "./serial-loads";

export type Load<T> = { status: "loading" } | { status: "ready"; data: T } | { status: "error"; error: string };

/**
 * Runs `load` whenever `key` changes and returns its state. Results of stale
 * runs are discarded. Keeps showing the previous data while reloading.
 *
 * `refresh` reruns it for the same key, e.g. when files changed. Refreshes wait
 * for the load in flight, and those asked for meanwhile run as one after it.
 */
export function useLoad<T>(key: string | null, load: () => Promise<T>, refresh: number = 0): Load<T> {
  const [state, setState] = useState<Load<T>>({ status: "loading" });
  const loads = useRef<SerialLoads | null>(null);

  useEffect(() => {
    if (key === null) return;
    const current = serialLoads(load, setState);
    loads.current = current;
    return () => {
      current.stop();
      loads.current = null;
    };
    // `load` changes with `key` by contract; the key alone decides when to rerun.
  }, [key]);

  useEffect(() => loads.current?.request(), [key, refresh]);

  return state;
}
