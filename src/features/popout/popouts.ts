// The pop-out windows (window-mode.ts): what each one shows and where it was. The main window
// keeps the list (popouts-store.ts), reopens the windows at launch and forgets one once it's
// closed; each pop-out reads its own entry when it loads. Pure.
import type { PanelParams } from "@/features/workspace/panels";
import type { TopTab } from "@/features/workspace/tabs-store";
import type { PopoutBounds } from "@/lib/api";
import type { AgentId, ProjectId } from "@/lib/protocol";

export interface Popout {
  id: string;
  projectId: ProjectId;
  /** The panel it opened on. Its dock's layout is saved like a tab's, under `popoutTabId`. */
  panel: PanelParams;
  title: string;
  /** Absent until the window first moves or resizes. */
  bounds?: PopoutBounds;
}

export type PopoutTab = Extract<TopTab, { kind: "detached" }>;

export const popoutTabId = (id: string) => `popout:${id}`;

/** The one top-level tab a pop-out window holds: a detached tab on its panel. */
export function popoutTab(popout: Popout): PopoutTab {
  return { id: popoutTabId(popout.id), kind: "detached", projectId: popout.projectId, panel: popout.panel, title: popout.title };
}

/**
 * Web pages are native webviews laid over the main window (src-tauri/src/browser), so the browser
 * stays there; everything else can have a window of its own.
 */
export function canPopOut(panel: PanelParams): boolean {
  return panel.kind !== "browser";
}

/** The pop-out opened on an agent, which shows it. */
export function popoutShowing(popouts: readonly Popout[], agentId: AgentId): Popout | undefined {
  return popouts.find((p) => p.panel.kind === "agent" && p.panel.agentId === agentId);
}

export function withPopout(popouts: readonly Popout[], popout: Popout): Popout[] {
  return [...popouts.filter((p) => p.id !== popout.id), popout];
}

export function withoutPopout(popouts: readonly Popout[], id: string): Popout[] {
  return popouts.filter((p) => p.id !== id);
}

export function withBounds(popouts: readonly Popout[], id: string, bounds: PopoutBounds): Popout[] {
  return popouts.map((p) => (p.id === id ? { ...p, bounds } : p));
}

/**
 * At launch: the pop-outs to open again, and those to forget because their project was removed
 * or their thread deleted while Muon was closed.
 */
export function sortForLaunch(
  popouts: readonly Popout[],
  projects: ReadonlySet<ProjectId>,
  isGone: (panel: PanelParams) => boolean,
): { reopen: Popout[]; forget: string[] } {
  const keeps = (p: Popout) => projects.has(p.projectId) && !isGone(p.panel);
  return { reopen: popouts.filter(keeps), forget: popouts.filter((p) => !keeps(p)).map((p) => p.id) };
}
