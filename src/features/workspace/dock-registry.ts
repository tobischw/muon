// The mounted docks (the shown tab's, and a few recently shown ones kept hidden; see `kept-tabs`)
// and work queued for a tab until its dock mounts.
import type { DockviewApi } from "dockview-react";
import { useTabs } from "./tabs-store";

const mounted = new Map<string, DockviewApi>();
const queued = new Map<string, ((api: DockviewApi) => void)[]>();

export function registerDock(tabId: string, api: DockviewApi): void {
  mounted.set(tabId, api);
  const work = queued.get(tabId) ?? [];
  queued.delete(tabId);
  work.forEach((fn) => fn(api));
}

export function unregisterDock(tabId: string): void {
  mounted.delete(tabId);
}

/** The dock on screen: the active tab's, when it has one. Hidden docks never count. */
export function activeDock(): { tabId: string; api: DockviewApi } | null {
  const tabId = useTabs.getState().activeTabId;
  const api = tabId ? mounted.get(tabId) : undefined;
  return tabId && api ? { tabId, api } : null;
}

/** Every mounted dock, shown or hidden, by tab. */
export function mountedDocks(): ReadonlyMap<string, DockviewApi> {
  return mounted;
}

/** Runs `fn` with the tab's dock now if it is mounted, otherwise as soon as it mounts. */
export function withDock(tabId: string, fn: (api: DockviewApi) => void): void {
  const api = mounted.get(tabId);
  if (api) fn(api);
  else queued.set(tabId, [...(queued.get(tabId) ?? []), fn]);
}
