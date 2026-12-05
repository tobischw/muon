// Which top-level tabs keep their dock mounted while hidden, so switching back is instant: no
// layout restore, no panel remounts, no extension frames reloading. Older ones unmount and are
// restored from their saved layouts, as before.
import { useRef } from "react";
import { isGlobalTab, useTabs, type TopTab } from "./tabs-store";

/** How many docks stay mounted, the shown one included. */
export const KEPT_DOCKS = 4;

export interface KeptTabs {
  /**
   * In the order they were mounted, which never changes while a tab stays kept: moving a dock in
   * the DOM would reload every iframe in it.
   */
  mounted: readonly string[];
  /** Most recently shown first. */
  recent: readonly string[];
}

export const NO_KEPT_TABS: KeptTabs = { mounted: [], recent: [] };

/**
 * The docks to keep once `activeId` is shown: it and the most recently shown others among
 * `docks` (the open tabs that have one), up to `limit`. Unchanged when nothing changed. Pure.
 */
export function keepTabs(kept: KeptTabs, activeId: string | null, docks: ReadonlySet<string>, limit = KEPT_DOCKS): KeptTabs {
  const shown = activeId !== null && docks.has(activeId) ? [activeId] : [];
  const recent = [...shown, ...kept.recent.filter((id) => id !== activeId && docks.has(id))].slice(0, limit);
  const mounted = [...kept.mounted.filter((id) => recent.includes(id)), ...shown.filter((id) => !kept.mounted.includes(id))];
  const same = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((id, i) => id === b[i]);
  return same(recent, kept.recent) && same(mounted, kept.mounted) ? kept : { mounted, recent };
}

/** The dock tabs to keep mounted, in a stable order. */
export function useKeptDockTabs(): TopTab[] {
  const tabs = useTabs((s) => s.tabs);
  const activeId = useTabs((s) => s.activeTabId);
  const kept = useRef(NO_KEPT_TABS);
  // Derived during render: `keepTabs` gives the same answer when run twice, as StrictMode does.
  kept.current = keepTabs(kept.current, activeId, new Set(tabs.filter((t) => !isGlobalTab(t)).map((t) => t.id)));
  return kept.current.mounted.flatMap((id) => tabs.filter((t) => t.id === id));
}
