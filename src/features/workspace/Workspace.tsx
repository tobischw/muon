import { useEffect, useState } from "react";
import {
  DockviewReact,
  positionToDirection,
  themeLight,
  type DockviewApi,
  type DockviewDidDropEvent,
  type DockviewReadyEvent,
} from "dockview-react";
import "dockview-react/dist/styles/dockview.css";
import "./dock-theme.css";
import { applyDetachedLayout, applyProjectLayout } from "./default-layout";
import { registerDock, unregisterDock } from "./dock-registry";
import { hasPanelDrag, isOverReferenceDrop, readPanelDrag } from "./drag";
import { GroupNewThread } from "./GroupNewThread";
import { GroupPanelsMenu } from "./GroupPanelsMenu";
import { loadLayout, saveLayout } from "./layout-storage";
import { PanelTab } from "./PanelTab";
import { PANEL_COMPONENTS } from "./panels/registry";
import { keepPinnedFirst } from "./pinned-tabs";
import { paramsOf, placePanel } from "./placement";
import { isGone } from "./close-deleted";
import { sanitizeLayout } from "./sanitize-layout";
import { trackFocus, useTabs, type TopTab } from "./tabs-store";
import { Watermark } from "./Watermark";

const TAB_COMPONENTS = { panel: PanelTab };
const SAVE_DELAY_MS = 300;

/** The dock of one top-level tab. Its layout is restored on mount and saved as it changes. */
export function Workspace({ tab }: { tab: TopTab }) {
  const [dock, setDock] = useState<DockviewApi | null>(null);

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
    ];
    registerDock(tab.id, dock);
    return () => {
      clearTimeout(saveTimer);
      subscriptions.forEach((s) => s.dispose());
      // Save now: a pending debounced save would be lost.
      saveLayout(tab.id, dock.toJSON());
      unregisterDock(tab.id);
    };
  }, [dock, tab.id]);

  return (
    <div className="muon-dock h-full">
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

/** A tree item dropped in the dock opens exactly where it landed. */
function onDidDrop(e: DockviewDidDropEvent) {
  const spec = e.nativeEvent instanceof DragEvent ? readPanelDrag(e.nativeEvent.dataTransfer) : null;
  if (!spec) return;
  const direction = positionToDirection(e.position);
  placePanel(e.api, spec, {
    keep: true,
    position: e.group
      ? { referenceGroup: e.group, direction, index: e.index }
      : { direction: direction === "within" ? "right" : direction },
  });
}
