// The activity bar's views: which it shows, in what order, and their badges. Pure.
import type { PanelContribution } from "@/lib/protocol";
import { panelKey, panelTitle, type PanelSpec, type StandaloneKind } from "../panels";

export interface SidebarView {
  /** The `panelKey` of its spec, so a dock panel showing it can be matched. */
  key: string;
  spec: PanelSpec;
  title: string;
  /** The contributed icon ("lucide:<name>" or a data: URL); null for Muon's own views. */
  icon: string | null;
  /** Shown in the tooltip, e.g. "⌘⇧E". */
  shortcut: string | null;
}

/** Muon's views, in their default order. */
const BUILT_IN: readonly StandaloneKind[] = ["threads", "fileTree", "search", "changes", "artifacts", "processes", "project"];

const SHORTCUTS: Partial<Record<StandaloneKind, string>> = { fileTree: "⌘⇧E", search: "⌘⇧F" };

/** Muon's views, then the extension panels that ask for a sidebar placement, by title. */
export function sidebarViews(panels: readonly PanelContribution[]): SidebarView[] {
  const builtIn = BUILT_IN.map((kind): SidebarView => {
    const spec: PanelSpec = { kind };
    return { key: panelKey(spec), spec, title: panelTitle(spec), icon: null, shortcut: SHORTCUTS[kind] ?? null };
  });
  const contributed = panels
    .filter((p) => p.placement === "sidebar")
    .sort((a, b) => a.title.localeCompare(b.title))
    .map((p): SidebarView => {
      const spec: PanelSpec = { kind: "extension", extensionId: p.extensionId, panelId: p.id, title: p.title };
      return { key: panelKey(spec), spec, title: p.title, icon: p.icon, shortcut: null };
    });
  return [...builtIn, ...contributed];
}

/**
 * `views` in the user's `order`. Views it doesn't name yet (a newly installed extension's) keep
 * their place after the view they follow by default; keys of views that are gone are ignored.
 */
export function orderViews(views: readonly SidebarView[], order: readonly string[]): SidebarView[] {
  const known = new Map(views.map((v) => [v.key, v]));
  const ordered = [...new Set(order)].flatMap((key) => known.get(key) ?? []);
  views.forEach((view, i) => {
    if (ordered.includes(view)) return;
    let after = -1;
    for (let j = i - 1; j >= 0 && after < 0; j--) after = ordered.indexOf(views[j]);
    ordered.splice(after + 1, 0, view);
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

export type BadgeTone = "waiting" | "working" | "idle";

export interface ViewBadge {
  count: number;
  /** The status color it's drawn in. */
  tone: BadgeTone;
  label: string;
}

export interface BadgeCounts {
  /** Threads waiting on the user. */
  waiting: number;
  /** Files the active thread changed. */
  changed: number;
  /** Processes running in the active thread, or the project. */
  running: number;
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** Badges by view key; views with nothing to count have none. */
export function viewBadges(counts: BadgeCounts): Record<string, ViewBadge> {
  const badges: Record<string, ViewBadge> = {};
  if (counts.waiting > 0) badges[panelKey({ kind: "threads" })] = { count: counts.waiting, tone: "waiting", label: plural(counts.waiting, "thread needs you", "threads need you") };
  if (counts.changed > 0) badges[panelKey({ kind: "changes" })] = { count: counts.changed, tone: "idle", label: plural(counts.changed, "changed file", "changed files") };
  if (counts.running > 0) badges[panelKey({ kind: "processes" })] = { count: counts.running, tone: "working", label: plural(counts.running, "process running", "processes running") };
  return badges;
}
