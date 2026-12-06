// Where panels go when opened without an explicit position, and preview reuse.
import type { AddPanelPositionOptions, DockviewApi, DockviewGroupPanel, IDockviewPanel } from "dockview-react";
import { isPanelParams, panelKey, panelTitle, PREVIEW_KINDS, type PanelKind, type PanelParams, type PanelSpec } from "./panels";

const MAIN: readonly PanelKind[] = ["agent", "newThread", "file", "diff", "artifact", "process"];
const SIDE: readonly PanelKind[] = ["project", "changes", "search"];
const NAV: readonly PanelKind[] = ["threads", "fileTree"];
/** Lives in its own group below the side views. */
const SHELF: readonly PanelKind[] = ["artifacts", "processes", "terminal"];
/** Web pages: beside the main content, so a thread and the page it's working on show together. */
const WEB: readonly PanelKind[] = ["browser"];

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
  return MAIN.includes(kind);
}

export function paramsOf(panel: IDockviewPanel): PanelParams | null {
  return isPanelParams(panel.params) ? panel.params : null;
}

/** Opens `spec` in the dock: focuses an existing panel, reuses the preview, or adds a new panel. */
export function placePanel(api: DockviewApi, spec: PanelSpec, options: OpenOptions = {}): IDockviewPanel {
  const existing = findPanel(api, spec);
  if (existing) {
    const params = paramsOf(existing)!;
    existing.api.updateParameters({ ...spec, preview: params.preview && !options.keep });
    existing.api.setActive();
    return existing;
  }

  const title = options.title ?? panelTitle(spec);
  const preview = !options.keep && !options.position && !options.beside && PREVIEW_KINDS.has(spec.kind) ? findPreview(api, spec.kind) : undefined;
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
    position: options.position ?? (options.beside ? besidePosition(api, spec.kind) : defaultPosition(api, spec.kind)),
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

function findPreview(api: DockviewApi, kind: PanelKind): IDockviewPanel | undefined {
  return api.panels.find((p) => {
    const params = paramsOf(p);
    return params?.kind === kind && params.preview;
  });
}

/**
 * Main content joins the main group, side views the side group, navigation the nav group.
 * Artifacts, processes and terminals share a group, else split off below the side views. Web
 * pages share a group, else split off to the right of the main content.
 */
function defaultPosition(api: DockviewApi, kind: PanelKind): AddPanelPositionOptions | undefined {
  const group = familyGroup(api, kind);
  if (group) return { referenceGroup: group, direction: "within" };
  if (api.groups.length === 0) return undefined;
  const family = familyOf(kind);
  const side = family === SHELF ? familyGroup(api, "project") : undefined;
  if (side) return { referenceGroup: side, direction: "below" };
  const main = family === WEB ? familyGroup(api, "agent") : undefined;
  if (main) return { referenceGroup: main, direction: "right" };
  return { direction: family === NAV ? "left" : "right" };
}

function besidePosition(api: DockviewApi, kind: PanelKind): AddPanelPositionOptions | undefined {
  const group = familyGroup(api, kind) ?? api.activeGroup;
  return group ? { referenceGroup: group, direction: "right" } : undefined;
}

function familyGroup(api: DockviewApi, kind: PanelKind): DockviewGroupPanel | undefined {
  const family = familyOf(kind);
  return api.groups.find((g) => g.panels.some((p) => family.includes(paramsOf(p)?.kind as PanelKind)));
}

function familyOf(kind: PanelKind): readonly PanelKind[] {
  return MAIN.includes(kind) ? MAIN : SIDE.includes(kind) ? SIDE : SHELF.includes(kind) ? SHELF : WEB.includes(kind) ? WEB : NAV;
}
