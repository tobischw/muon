import { useEffect, useEffectEvent } from "react";

/** Elements that already give Enter a meaning: activating, submitting, typing or picking. */
const OWNS_ENTER = "button, a, textarea, select, [contenteditable=true], [role^=menuitem], [role=option]";

export function ownsEnter(target: EventTarget | null): boolean {
  if (target instanceof HTMLInputElement) return target.type !== "radio" && target.type !== "checkbox";
  return target instanceof Element && target.closest(OWNS_ENTER) !== null;
}

/** Runs `onEnter` when Enter is pressed anywhere that doesn't handle Enter itself. */
export function useEnterKey(onEnter: () => void) {
  const handle = useEffectEvent(onEnter);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Enter" || e.defaultPrevented || e.isComposing) return;
      if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || ownsEnter(e.target)) return;
      e.preventDefault();
      handle();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
