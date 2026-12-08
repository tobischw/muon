// Where each kind of panel belongs when it opens without an explicit position: its home area.
// Pure; placement.ts turns an area into a dock group.
import type { PanelPlacement } from "@/lib/protocol";
import type { PanelKind, PanelSpec } from "./panels";

/**
 * The dock's three areas. The sidebar is the activity bar's group on the left (or, without the
 * bar, the groups of views around the main content); center is the main content, threads and the
 * things they're about; bottom is a strip under the center for terminals and process output.
 */
export type Area = "sidebar" | "center" | "bottom";

/** Every kind's home. Extension panels take theirs from their manifest (see `homeOf`). */
export const HOMES: Readonly<Record<Exclude<PanelKind, "extension">, Area>> = {
  // The activity bar's views.
  threads: "sidebar",
  fileTree: "sidebar",
  search: "sidebar",
  changes: "sidebar",
  git: "sidebar",
  artifacts: "sidebar",
  // A list with a running badge on the activity bar, so it lives where the bar shows it.
  processes: "sidebar",
  project: "sidebar",
  skills: "sidebar",
  people: "sidebar",
  team: "sidebar",
  // What a thread is about, beside or in place of it.
  newThread: "center",
  agent: "center",
  file: "center",
  diff: "center",
  artifact: "center",
  gitDiff: "center",
  skill: "center",
  browser: "center",
  // Shells and process output.
  terminal: "bottom",
  process: "bottom",
};

/**
 * Center kinds that take a group of their own beside the main content rather than a tab in front
 * of it: a web page shows next to the thread working on it.
 */
const OWN_GROUP: ReadonlySet<PanelKind> = new Set(["browser"]);

/** An extension panel's home: as its manifest asks, else the center. */
export function contributedHome(placement: PanelPlacement | null | undefined): Area {
  return placement ?? "center";
}

/** Where `spec` opens by default. `placementOf` reads an extension panel's manifest placement. */
export function homeOf(spec: PanelSpec, placementOf: (spec: Extract<PanelSpec, { kind: "extension" }>) => PanelPlacement | null = () => null): Area {
  return spec.kind === "extension" ? contributedHome(placementOf(spec)) : HOMES[spec.kind];
}

export function takesOwnGroup(kind: PanelKind): boolean {
  return OWN_GROUP.has(kind);
}

/** When areas tie, the main content wins, then the bottom. */
const TIE_ORDER: readonly Area[] = ["center", "bottom", "sidebar"];

/** The area a group of panels with these homes belongs to: the most common, the center when empty. */
export function majorityArea(homes: readonly Area[]): Area {
  const count = (area: Area) => homes.filter((h) => h === area).length;
  return TIE_ORDER.reduce((best, area) => (count(area) > count(best) ? area : best), TIE_ORDER[0]);
}

/** A dock group as choosing one sees it. */
export interface GroupFacts<G> {
  group: G;
  area: Area;
  active: boolean;
  /** Holds a panel that opens the same way (same kind, or the same extension panel). */
  holdsSame: boolean;
}

/**
 * The group in `area` a new panel joins as a tab: one already holding the same kind (the active
 * one if several), else the active group if it's there, else the first. Kinds with a group of
 * their own join only a group holding their kind. None means the area needs a group made.
 */
export function chooseGroup<G>(groups: readonly GroupFacts<G>[], area: Area, ownGroup: boolean): G | undefined {
  const inArea = groups.filter((g) => g.area === area && (!ownGroup || g.holdsSame));
  const same = inArea.filter((g) => g.holdsSame);
  return (same.find((g) => g.active) ?? same[0] ?? inArea.find((g) => g.active) ?? inArea[0])?.group;
}
