// An extension's panels close when it's uninstalled or disabled, as an agent's do when its thread
// is deleted. Disabled for one project only, its panels stay and say it isn't available there.
import { useExtensions } from "@/features/extensions/store";
import type { ExtensionList } from "@/lib/protocol";
import { closePanelsWhere } from "./close-deleted";
import { isPanelParams } from "./panels";

/** Extensions that were on and now are uninstalled or disabled globally. */
export function turnedOff(previous: ExtensionList | null, next: ExtensionList | null): Set<string> {
  if (!previous || !next) return new Set();
  const on = new Set(next.extensions.filter((e) => e.enabledGlobally).map((e) => e.id));
  return new Set(previous.extensions.filter((e) => e.enabledGlobally && !on.has(e.id)).map((e) => e.id));
}

/** Whether saved panel params show a panel of one of `extensions`. */
export function showsExtension(params: unknown, extensions: ReadonlySet<string>): boolean {
  return isPanelParams(params) && params.kind === "extension" && extensions.has(params.extensionId);
}

/** Closes the panels of extensions as they're turned off. Returns the unsubscribe function. */
export function followTurnedOffExtensions(): () => void {
  return useExtensions.subscribe((state, previous) => {
    if (state.list === previous.list) return;
    const off = turnedOff(previous.list, state.list);
    if (off.size > 0) closePanelsWhere((params) => showsExtension(params, off));
  });
}
