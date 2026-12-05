import { useEffect, useRef } from "react";
import { useFocus, type FocusableInput } from "@/store/focus";

/** Focuses (and selects) the returned input whenever a shortcut asks for it. */
export function useFocusRequest(target: FocusableInput) {
  const ref = useRef<HTMLInputElement>(null);
  const request = useFocus((s) => (s.input?.target === target ? s.input.n : 0));
  useEffect(() => {
    if (request === 0) return;
    ref.current?.focus();
    ref.current?.select();
  }, [request]);
  return ref;
}
