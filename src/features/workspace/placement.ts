// Where panels go when opened without an explicit position: their home area (placement-homes), or
// where the user last dragged their kind (panel-places). Also preview reuse.
import type { AddPanelPositionOptions, DockviewApi, DockviewGroupPanel, IDockviewPanel } from "dockview-react";
import { useExtensions } from "@/features/extensions/store";
import type { PanelPlacement } from "@/lib/protocol";
import { BOTTOM_GROUP_ID, SIDEBAR_GROUP_ID } from "./dock-groups";
import { placeKey, rememberedPlace } from "./panel-places";
import { isPanelParams, panelKey, panelTitle, PREVIEW_KINDS, type PanelKind, type PanelParams, type PanelSpec } from "./panels";
import { chooseGroup, HOMES, homeOf, majorityArea, takesOwnGroup, type Area, type GroupFacts } from "./placement-homes";

/** The bottom strip's share of the dock's height when it's made. */
const BOTTOM_SHARE = 0.3;

export interface OpenOptions {
  /** Opens it kept rather than as a preview, which the next open of its kind replaces. */
  keep?: boolean;
  position?: AddPanelPositionOptions;
  /** Splits to the right of the group the panel would otherwise join. */
  beside?: boolean;
  /** Title for panels that can't compute their own (agent titles come from the agents store). */
  title?: string;
}

/** Main content: threads, files and diffs, as opposed to the views around them. */
export function isMainKind(kind: PanelKind): boolean {
  return kind !== "extension" && HOMES[kind] === "center";
}

export function paramsOf(panel: IDockviewPanel): PanelParams | null {
  return isPanelParams(panel.params) ? panel.params : null;
}

/** Opens `spec` in the dock: focuses an existing panel, reuses the preview, or adds a new panel. */
export function placePanel(api: DockviewApi, spec: PanelSpec, options: OpenOptions = {}): IDockviewPanel {
  const panel = place(api, spec, options);
  // Focus mode hides every group but one; a panel shown outside it ends focus mode, to be seen.
  if (api.hasMaximizedGroup() && !panel.api.isMaximized()) api.exitMaximizedGroup();
  return panel;
}

function place(api: DockviewApi, spec: PanelSpec, options: OpenOptions): IDockviewPanel {
  const existing = findPanel(api, spec);
  if (existing) {
    const params = paramsOf(existing)!;
    existing.api.updateParameters({ ...spec, preview: params.preview && !options.keep });
    existing.api.setActive();
    return existing;
  }

  const title = options.title ?? panelTitle(spec);
  const area = targetArea(spec);
  const preview = !options.keep && !options.position && !options.beside && PREVIEW_KINDS.has(spec.kind) ? findPreview(api, spec.kind, area) : undefined;
  if (preview) {
    preview.api.updateParameters({ ...spec, preview: true });
    preview.api.setTitle(title);
    preview.api.setActive();
    return preview;
  }

  return api.addPanel<PanelParams>({
    id: `${spec.kind}:${crypto.randomUUID()}`,
    component: spec.kind,
    tabComponent: "panel",
    title,
    params: { ...spec, preview: !options.keep && PREVIEW_KINDS.has(spec.kind) },
    // Extension panels are iframes, which reload whenever their DOM node moves. Keep them
    // mounted in place so dragging or switching tabs doesn't restart the extension.
    renderer: spec.kind === "extension" ? "always" : undefined,
    position: options.position ?? (options.beside ? besidePosition(api, spec, area) : homePosition(api, spec, area)),
  });
}

/** Shows `spec` in `group`: moves it there if it's open elsewhere, else adds it. */
export function placePanelInGroup(api: DockviewApi, spec: PanelSpec, group: DockviewGroupPanel): void {
  const existing = findPanel(api, spec);
  if (existing && existing.group !== group) existing.api.moveTo({ group });
  placePanel(api, spec, { position: { referenceGroup: group, direction: "within" } });
}

/** The open panel showing the same thing as `spec`. */
export function findPanel(api: DockviewApi, spec: PanelSpec): IDockviewPanel | undefined {
  const key = panelKey(spec);
  return api.panels.find((p) => {
    const params = paramsOf(p);
    return params !== null && panelKey(params) === key;
  });
}

/** Where `spec` opens: where the user last dragged its kind, else its home. */
function targetArea(spec: PanelSpec): Area {
  return rememberedPlace(spec) ?? homeArea(spec);
}

/** Its home, an extension panel's as its manifest asks. */
export function homeArea(spec: PanelSpec): Area {
  return homeOf(spec, contributedPlacement);
}

/** Its home for the sidebar group and the bottom strip; otherwise what most of its panels belong to. */
export function groupArea(group: DockviewGroupPanel): Area {
  if (group.id === SIDEBAR_GROUP_ID) return "sidebar";
  if (group.id === BOTTOM_GROUP_ID) return "bottom";
  return majorityArea(group.panels.flatMap((p) => {
    const params = paramsOf(p);
    return params ? [homeArea(params)] : [];
  }));
}

function contributedPlacement(spec: Extract<PanelSpec, { kind: "extension" }>): PanelPlacement | null {
  const panels = useExtensions.getState().contributions?.panels ?? [];
  return panels.find((p) => p.extensionId === spec.extensionId && p.id === spec.panelId)?.placement ?? null;
}

/** The preview of this kind to reuse, in the area it would open in. */
function findPreview(api: DockviewApi, kind: PanelKind, area: Area): IDockviewPanel | undefined {
  return api.panels.find((p) => {
    const params = paramsOf(p);
    return params?.kind === kind && params.preview && groupArea(p.group) === area;
  });
}

function groupFacts(api: DockviewApi, spec: PanelSpec): GroupFacts<DockviewGroupPanel>[] {
  const key = placeKey(spec);
  return api.groups.map((group) => ({
    group,
    area: groupArea(group),
    active: group === api.activeGroup,
    holdsSame: group.panels.some((p) => {
      const params = paramsOf(p);
      return params !== null && placeKey(params) === key;
    }),
  }));
}

/**
 * A tab in a group of the area, if there is one. Otherwise the area is made: the bottom strip
 * under the main content, a group beside it for kinds with their own (a web page), a center
 * group beside the sidebar or above the bottom strip, or a group at the far left for side views.
 * The sidebar itself is never made here; the activity bar does that.
 */
function homePosition(api: DockviewApi, spec: PanelSpec, area: Area): AddPanelPositionOptions | undefined {
  const facts = groupFacts(api, spec);
  const group = chooseGroup(facts, area, takesOwnGroup(spec.kind));
  if (group) return { referenceGroup: group, direction: "within" };
  if (api.groups.length === 0) return undefined;
  const main = chooseGroup(facts, "center", false);
  const sidebar = facts.find((g) => g.area === "sidebar")?.group;
  switch (area) {
    case "bottom":
      return { referenceGroup: addBottom(api, main, sidebar), direction: "within" };
    case "center": {
      if (main) return { referenceGroup: main, direction: "right" };
      const bottom = facts.find((g) => g.area === "bottom")?.group;
      if (bottom) return { referenceGroup: bottom, direction: "above" };
      return sidebar ? { referenceGroup: sidebar, direction: "right" } : { direction: "right" };
    }
    case "sidebar":
      return { direction: "left" };
  }
}

/** A new bottom strip under the main content, a share of the dock's height. */
function addBottom(api: DockviewApi, main: DockviewGroupPanel | undefined, sidebar: DockviewGroupPanel | undefined): DockviewGroupPanel {
  const id = api.groups.some((g) => g.id === BOTTOM_GROUP_ID) ? undefined : BOTTOM_GROUP_ID;
  const group = main
    ? api.addGroup({ id, referenceGroup: main, direction: "below" })
    : sidebar
      ? api.addGroup({ id, referenceGroup: sidebar, direction: "right" })
      : api.addGroup({ id, direction: "below" });
  if (api.height > 0) group.api.setSize({ height: Math.round(api.height * BOTTOM_SHARE) });
  return group;
}

function besidePosition(api: DockviewApi, spec: PanelSpec, area: Area): AddPanelPositionOptions | undefined {
  const group = chooseGroup(groupFacts(api, spec), area, false) ?? api.activeGroup;
  return group ? { referenceGroup: group, direction: "right" } : undefined;
}
