import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  DockviewReact,
  positionToDirection,
  themeLight,
  type DockviewApi,
  type DockviewDidDropEvent,
  type DockviewReadyEvent,
  type IDockviewPanel,
} from "dockview-react";
import "dockview-react/dist/styles/dockview.css";
import "./dock-theme.css";
import { applyDetachedLayout, applyProjectLayout } from "./default-layout";
import { registerDock, unregisterDock } from "./dock-registry";
import { DockShownContext } from "./dock-shown";
import { rememberDraggedPlaces } from "./drag-places";
import { escapeLeavesFocus, exitFocusMode } from "./focus-mode";
import { hasPanelDrag, isOverReferenceDrop, readPanelDrag } from "./drag";
import { GroupNewThread } from "./GroupNewThread";
import { GroupPanelsMenu } from "./GroupPanelsMenu";
import { loadLayout, saveLayout } from "./layout-storage";
import { PanelTab } from "./PanelTab";
import { PANEL_COMPONENTS } from "./panels/registry";
import { keepPinnedFirst } from "./pinned-tabs";
import { findPanel, paramsOf, placePanel } from "./placement";
import { isGone } from "./close-deleted";
import { sanitizeLayout } from "./sanitize-layout";
import { ActivityBar } from "./sidebar/ActivityBar";
import { useActivityBarOn } from "./sidebar/setting";
import { adoptSidebar, followFocus, syncSidebarChrome } from "./sidebar/sidebar-group";
import { trackFocus, useTabs, type TopTab } from "./tabs-store";
import { Watermark } from "./Watermark";

const TAB_COMPONENTS = { panel: PanelTab };
const SAVE_DELAY_MS = 300;

interface WorkspaceProps {
  tab: TopTab;
  /** False while it's kept mounted behind another tab (see `kept-tabs`). */
  shown: boolean;
}

/** The dock of one top-level tab. Its layout is restored on mount and saved as it changes. */
export function Workspace({ tab, shown }: WorkspaceProps) {
  const [dock, setDock] = useState<DockviewApi | null>(null);
  const frameRef = useRef<HTMLDivElement>(null);
  // Project tabs only: a detached tab holds one panel, with nothing to switch between.
  const barProject = useActivityBarOn() && tab.kind === "project" ? tab.projectId : null;
  const activityBar = barProject !== null;

  // dockview keeps one instance across React's StrictMode remount and calls onReady only
  // once, so onReady just restores the layout; registration and listeners live in an
  // effect, which re-subscribes after every (simulated or real) remount.
  const onReady = ({ api }: DockviewReadyEvent) => {
    restore(api, tab);
    setDock(api);
  };

  useEffect(() => {
    if (!dock) return;
    trackFocus(tab.id, dock.activePanel ? paramsOf(dock.activePanel) : null);
    let saveTimer: ReturnType<typeof setTimeout> | undefined;
    const subscriptions = [
      dock.onDidLayoutChange(() => {
        keepPinnedFirst(dock);
        clearTimeout(saveTimer);
        saveTimer = setTimeout(() => saveLayout(tab.id, dock.toJSON()), SAVE_DELAY_MS);
      }),
      dock.onDidActivePanelChange((e) => trackFocus(tab.id, e.panel ? paramsOf(e.panel) : null)),
      // Accept drags of tree items so they can be dropped anywhere in the dock, except on a
      // composer, where they insert the file's path instead.
      dock.onUnhandledDragOver((e) => {
        const drag = e.nativeEvent;
        if (drag instanceof DragEvent && hasPanelDrag(drag.dataTransfer) && !isOverReferenceDrop(drag)) e.accept();
      }),
      rememberDraggedPlaces(dock),
    ];
    registerDock(tab.id, dock);
    return () => {
      clearTimeout(saveTimer);
      subscriptions.forEach((s) => s.dispose());
      // Save now: a pending debounced save would be lost. A closed tab's layout is gone for good.
      if (useTabs.getState().tabs.some((t) => t.id === tab.id)) saveLayout(tab.id, dock.toJSON());
      unregisterDock(tab.id);
    };
  }, [dock, tab.id]);

  useEffect(() => {
    if (!dock) return;
    if (activityBar) adoptSidebar(dock);
    syncSidebarChrome(dock, activityBar);
    if (!activityBar) return;
    // A sidebar made later (the first click after its last view was dragged out) is marked too.
    const subscriptions = [dock.onDidLayoutChange(() => syncSidebarChrome(dock, true)), dock.onDidActivePanelChange((e) => followFocus(e.panel))];
    return () => subscriptions.forEach((s) => s.dispose());
  }, [dock, activityBar]);

  // Esc leaves focus mode, unless something else on screen took it.
  useEffect(() => {
    if (!dock || !shown) return;
    const onKey = (e: KeyboardEvent) => {
      if (escapeLeavesFocus(e) && exitFocusMode(dock)) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [dock, shown]);

  // Hidden, the dock skips resizes. Catch up before it shows, not a frame later; a no-op when the
  // size is unchanged.
  useLayoutEffect(() => {
    const frame = frameRef.current;
    if (dock && shown && frame) dock.layout(frame.clientWidth, frame.clientHeight);
  }, [dock, shown]);

  // The bar comes and goes beside the dock, never around it: re-parenting the dock would remount
  // every panel and reload extension frames.
  return (
    <div className={activityBar ? "muon-floating flex h-full" : "flex h-full"}>
      {barProject && <ActivityBar dock={dock} projectId={barProject} />}
      <div ref={frameRef} className="muon-dock h-full min-w-0 flex-1">
        <DockShownContext value={shown}>
          <DockviewReact
            key={tab.id}
            theme={themeLight}
            components={PANEL_COMPONENTS}
            tabComponents={TAB_COMPONENTS}
            watermarkComponent={Watermark}
            leftHeaderActionsComponent={GroupNewThread}
            rightHeaderActionsComponent={GroupPanelsMenu}
            onReady={onReady}
            onDidDrop={onDidDrop}
          />
        </DockShownContext>
      </div>
    </div>
  );
}

function restore(api: DockviewApi, tab: TopTab) {
  const saved = loadLayout(tab.id);
  if (saved) {
    try {
      // Panels of kinds that no longer exist, or of deleted threads, are dropped; the rest stays.
      api.fromJSON(
        sanitizeLayout(saved, (component, params) => Object.hasOwn(PANEL_COMPONENTS, component) && !isGone(params)),
      );
      return;
    } catch {
      // A layout dockview can't read; fall back to the default.
    }
  }
  if (tab.kind === "detached") applyDetachedLayout(api, tab.panel, tab.title);
  else applyProjectLayout(api, useTabs.getState().activeAgent[tab.id] ?? null);
}

/** A tree item or activity bar icon dropped in the dock opens exactly where it landed. */
function onDidDrop(e: DockviewDidDropEvent) {
  const spec = e.nativeEvent instanceof DragEvent ? readPanelDrag(e.nativeEvent.dataTransfer) : null;
  if (!spec) return;
  const direction = positionToDirection(e.position);
  const existing = findPanel(e.api, spec);
  if (existing) {
    moveDropped(e, existing, direction === "within" ? "right" : direction);
    return;
  }
  placePanel(e.api, spec, {
    keep: true,
    position: e.group
      ? { referenceGroup: e.group, direction, index: e.index }
      : { direction: direction === "within" ? "right" : direction },
  });
}

/** Already open, it moves there rather than only being focused where it was. */
function moveDropped(e: DockviewDidDropEvent, panel: IDockviewPanel, edge: "left" | "right" | "above" | "below") {
  if (e.group) panel.api.moveTo({ group: e.group, position: e.position, index: e.index });
  else panel.api.moveTo({ group: e.api.addGroup({ direction: edge }) });
  panel.api.setActive();
}
