import { useLayoutEffect, useRef } from "react";
import { fadeIn } from "@/lib/motion";

/** A ref whose element fades in again when `key` changes, e.g. a preview panel showing something else. */
export function useFadeOnChange<T extends HTMLElement>(key: string) {
  const ref = useRef<T>(null);
  const shown = useRef(key);
  useLayoutEffect(() => {
    if (shown.current === key) return;
    shown.current = key;
    fadeIn(ref.current);
  }, [key]);
  return ref;
}
