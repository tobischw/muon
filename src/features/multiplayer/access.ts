// Whether this Mac offers Share and Join (docs/multiplayer/ux.md §3–4). Shared projects turn on
// when someone shares or joins, so both are always offered, unless the organization's managed
// settings hold shared projects off. Pure.
import type { Preferences } from "@/lib/protocol";

const ENABLED = "multiplayer.enabled";

export const LOCKED_OFF_LINE = "Your organization turned shared projects off on this Mac.";

/** Held off by managed settings: nothing turns shared projects on. */
export function lockedOff(prefs: Preferences | null): boolean {
  return !!prefs && prefs.locked.includes(ENABLED) && prefs.values[ENABLED] !== true;
}

/** Whether Share and Join are offered: always, unless an organization keeps shared projects off. */
export function offersSharing(prefs: Preferences | null): boolean {
  return !lockedOff(prefs);
}
