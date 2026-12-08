// The activity bar's icons: which it shows, in what order, and their badges. Pure.
//
// The bar mirrors the sidebar group: one icon per panel in it, whatever its kind. A default view
// (Threads, Files, Search, … and extension panels that ask for the sidebar) also has an icon while
// it isn't open anywhere, so it can always be brought back; dragged elsewhere, it has none.
import { requestsLabel } from "@/features/multiplayer/join-requests";
import type { PanelContribution } from "@/lib/protocol";
import { panelKey, panelTitle, type PanelSpec, type StandaloneKind } from "../panels";

/** One icon of the bar. */
export interface BarItem {
  /** The `panelKey` of its spec, so a dock panel showing it can be matched. */
  key: string;
  spec: PanelSpec;
  title: string;
  /** Shown in the tooltip, e.g. "⌘⇧E". */
  shortcut: string | null;
}

/** A panel of the dock, as the bar sees it. */
export interface DockPanel {
  key: string;
  spec: PanelSpec;
  title: string;
  inSidebar: boolean;
}

/** Muon's views, in their default order. */
const BUILT_IN: readonly StandaloneKind[] = ["threads", "fileTree", "search", "sourceControl", "artifacts", "processes", "project", "skills", "people"];

const SHORTCUTS: Partial<Record<StandaloneKind, string>> = { fileTree: "⌘⇧E", search: "⌘⇧F" };

/**
 * The default views: Muon's, then the extension panels that ask for a sidebar placement, by title.
 * The Team view is one of them only where a team signs in with a company account.
 */
export function defaultViews(panels: readonly PanelContribution[], team = false): BarItem[] {
  const kinds: readonly StandaloneKind[] = team ? [...BUILT_IN, "team"] : BUILT_IN;
  const builtIn = kinds.map((kind): BarItem => {
    const spec: PanelSpec = { kind };
    return { key: panelKey(spec), spec, title: panelTitle(spec), shortcut: SHORTCUTS[kind] ?? null };
  });
  const contributed = panels
    .filter((p) => p.placement === "sidebar")
    .sort((a, b) => a.title.localeCompare(b.title))
    .map((p): BarItem => {
      const spec: PanelSpec = { kind: "extension", extensionId: p.extensionId, panelId: p.id, title: p.title };
      return { key: panelKey(spec), spec, title: p.title, shortcut: null };
    });
  return [...builtIn, ...contributed];
}

/**
 * The bar's icons before the user's order: the default views that are in the sidebar or not open
 * at all, in their default order, then the sidebar's other panels in tab order.
 */
export function barItems(defaults: readonly BarItem[], panels: readonly DockPanel[]): BarItem[] {
  const inSidebar = new Set(panels.filter((p) => p.inSidebar).map((p) => p.key));
  const open = new Set(panels.map((p) => p.key));
  const isDefault = new Set(defaults.map((v) => v.key));
  const views = defaults.filter((v) => inSidebar.has(v.key) || !open.has(v.key));
  const others = panels
    .filter((p, i) => p.inSidebar && !isDefault.has(p.key) && panels.findIndex((q) => q.key === p.key && q.inSidebar) === i)
    .map((p): BarItem => ({ key: p.key, spec: p.spec, title: p.title, shortcut: null }));
  return [...views, ...others];
}

/**
 * `items` in the user's `order`. Items it doesn't name yet (a panel just dragged in, a newly
 * installed extension's view) keep their place after the item they follow by default; keys of
 * items that are gone are ignored.
 */
export function orderItems<T extends { key: string }>(items: readonly T[], order: readonly string[]): T[] {
  const known = new Map(items.map((v) => [v.key, v]));
  const ordered = [...new Set(order)].flatMap((key) => known.get(key) ?? []);
  items.forEach((item, i) => {
    if (ordered.includes(item)) return;
    let after = -1;
    for (let j = i - 1; j >= 0 && after < 0; j--) after = ordered.indexOf(items[j]);
    ordered.splice(after + 1, 0, item);
  });
  return ordered;
}

/** `keys` with `moved` put where `target` is: before it when moving up, after it when moving down. */
export function reorder(keys: readonly string[], moved: string, target: string): string[] {
  const from = keys.indexOf(moved);
  const to = keys.indexOf(target);
  if (from < 0 || to < 0 || from === to) return [...keys];
  const rest = keys.filter((k) => k !== moved);
  rest.splice(to, 0, moved);
  return rest;
}

/** `keys` with `key` put just before `before`, or last without one: a panel dropped on the bar. */
export function insertBefore(keys: readonly string[], key: string, before: string | null): string[] {
  const rest = keys.filter((k) => k !== key);
  const at = before === null ? -1 : rest.indexOf(before);
  rest.splice(at < 0 ? rest.length : at, 0, key);
  return rest;
}

export type BadgeTone = "waiting" | "working" | "done" | "idle";

export interface ViewBadge {
  count: number;
  /** The status color it's drawn in. */
  tone: BadgeTone;
  label: string;
}

export interface BadgeCounts {
  /** Threads waiting on the user. */
  waiting: number;
  /** Threads that finished in the last few minutes: worth a look. */
  finished: number;
  /** Threads whose agents are working. */
  working: number;
  /** Files the active thread changed. */
  changed: number;
  /** Processes running in the active thread, or the project. */
  running: number;
  /** People waiting to be let in to a shared project. */
  joining: number;
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

function threadsBadge({ waiting, finished, working }: BadgeCounts): ViewBadge | null {
  if (waiting > 0) return { count: waiting, tone: "waiting", label: plural(waiting, "thread needs you", "threads need you") };
  if (finished > 0) return { count: finished, tone: "done", label: plural(finished, "thread just finished", "threads just finished") };
  if (working > 0) return { count: working, tone: "working", label: plural(working, "thread working", "threads working") };
  return null;
}

/**
 * Badges extensions put on their sidebar panels' icons (`muon.ui.setBadge`), by view key: counts by
 * `<extensionId>/<panelId>`, for panels an active extension still contributes. Drawn without color.
 */
export function extensionBadges(counts: Readonly<Record<string, number>>, panels: readonly PanelContribution[]): Record<string, ViewBadge> {
  const badges: Record<string, ViewBadge> = {};
  for (const p of panels) {
    const count = counts[`${p.extensionId}/${p.id}`];
    if (!count) continue;
    const spec: PanelSpec = { kind: "extension", extensionId: p.extensionId, panelId: p.id, title: p.title };
    badges[panelKey(spec)] = { count, tone: "idle", label: String(count) };
  }
  return badges;
}

/**
 * Badges by view key; views with nothing to count have none. Threads shows what matters most:
 * threads that need you, else ones that just finished, else how many are working.
 */
export function viewBadges(counts: BadgeCounts): Record<string, ViewBadge> {
  const badges: Record<string, ViewBadge> = {};
  const threads = threadsBadge(counts);
  if (threads) badges[panelKey({ kind: "threads" })] = threads;
  if (counts.changed > 0) badges[panelKey({ kind: "sourceControl" })] = { count: counts.changed, tone: "idle", label: plural(counts.changed, "changed file", "changed files") };
  if (counts.running > 0) badges[panelKey({ kind: "processes" })] = { count: counts.running, tone: "working", label: plural(counts.running, "process running", "processes running") };
  if (counts.joining > 0) badges[panelKey({ kind: "people" })] = { count: counts.joining, tone: "waiting", label: requestsLabel(counts.joining) };
  return badges;
}
