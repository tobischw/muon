// Arrow-key movement through a menu's items, skipping disabled ones and wrapping around.

export type RovingKey = "ArrowDown" | "ArrowUp" | "Home" | "End";

export function isRovingKey(key: string): key is RovingKey {
  return key === "ArrowDown" || key === "ArrowUp" || key === "Home" || key === "End";
}

/** The index to focus after `key`, from `current` (-1 for none), or null if nothing is enabled. */
export function nextIndex(current: number, key: RovingKey, enabled: readonly boolean[]): number | null {
  const count = enabled.length;
  if (!enabled.some(Boolean)) return null;
  const step = key === "ArrowUp" || key === "End" ? -1 : 1;
  // Home and End search from just outside the list, and so does an arrow with nothing focused.
  const fromStart = key === "Home" || (current < 0 && step > 0);
  const fromEnd = key === "End" || (current < 0 && step < 0);
  let index = fromStart ? -1 : fromEnd ? count : current;
  for (let i = 0; i < count; i++) {
    index = (((index + step) % count) + count) % count;
    if (enabled[index]) return index;
  }
  return null;
}
