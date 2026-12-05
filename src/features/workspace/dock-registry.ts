// The mounted dock (only the active top-level tab is mounted) and work queued for a tab until it is.
import type { DockviewApi } from "dockview-react";

let mounted: { tabId: string; api: DockviewApi } | null = null;
const queued = new Map<string, ((api: DockviewApi) => void)[]>();

export function registerDock(tabId: string, api: DockviewApi): void {
  mounted = { tabId, api };
  const work = queued.get(tabId) ?? [];
  queued.delete(tabId);
  work.forEach((fn) => fn(api));
}

export function unregisterDock(tabId: string): void {
  if (mounted?.tabId === tabId) mounted = null;
}

export function mountedDock(): { tabId: string; api: DockviewApi } | null {
  return mounted;
}

/** Runs `fn` with the tab's dock now if it is mounted, otherwise as soon as it mounts. */
export function withDock(tabId: string, fn: (api: DockviewApi) => void): void {
  if (mounted?.tabId === tabId) fn(mounted.api);
  else queued.set(tabId, [...(queued.get(tabId) ?? []), fn]);
}
