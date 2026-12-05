import { useEffect, useState } from "react";

export type Load<T> = { status: "loading" } | { status: "ready"; data: T } | { status: "error"; error: string };

/**
 * Runs `load` whenever `key` changes and returns its state. Results of stale
 * runs are discarded. Keeps showing the previous data while reloading.
 */
export function useLoad<T>(key: string | null, load: () => Promise<T>): Load<T> {
  const [state, setState] = useState<Load<T>>({ status: "loading" });

  useEffect(() => {
    if (key === null) return;
    let current = true;
    load().then(
      (data) => current && setState({ status: "ready", data }),
      (err: unknown) => current && setState({ status: "error", error: String(err) }),
    );
    return () => {
      current = false;
    };
    // `load` changes with `key` by contract; the key alone decides when to rerun.
  }, [key]);

  return state;
}
