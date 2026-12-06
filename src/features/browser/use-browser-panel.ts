// A browser panel's wiring: its native page follows the viewport element, shows only while the
// panel and its dock are on screen, and what the page reports (address, title, icon) goes into
// the panel's params and tab, so a saved layout reopens it where it was.
import { useContext, useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import type { DockviewApi, DockviewPanelApi } from "dockview-react";
import type { BrowserCommand } from "@/lib/api";
import { openExternal } from "@/lib/os";
import { DockShownContext } from "@/features/workspace/dock-shown";
import type { SpecOf, TabFlags } from "@/features/workspace/panels";
import { hostOf } from "./address";
import { followPages, usePage, type PageState } from "./pages";
import { registerBrowserPanel } from "./shortcuts";
import { browserIdOf, commandView, mountView, navigateView, showView, syncViews, unmountView } from "./views";

type BrowserParams = SpecOf<"browser"> & TabFlags;

interface BrowserPanelRefs {
  panel: RefObject<HTMLElement | null>;
  viewport: RefObject<HTMLElement | null>;
  address: RefObject<HTMLInputElement | null>;
}

export interface BrowserPanelState {
  page: PageState;
  navigate: (url: string) => void;
  run: (command: BrowserCommand) => void;
  openInSystem: () => void;
}

export function useBrowserPanel(api: DockviewPanelApi, containerApi: DockviewApi, params: BrowserParams, refs: BrowserPanelRefs): BrowserPanelState {
  const id = browserIdOf(api.id);
  const page = usePage(id);
  // The address it opens on; later changes come from the page itself.
  const initialUrl = useRef(params.url ?? null);
  const dockShown = useContext(DockShownContext);
  const panelVisible = usePanelVisible(api);
  const shown = dockShown && panelVisible;

  useLayoutEffect(() => {
    followPages();
    if (refs.viewport.current) mountView(id, refs.viewport.current, initialUrl.current);
    return () => unmountView(id);
  }, [id, refs.viewport]);

  useEffect(() => showView(id, shown), [id, shown]);

  // A panel moves without resizing when a neighbor's sash moves or its group moves.
  useEffect(() => {
    const subscriptions = [api.onDidDimensionsChange(syncViews), api.onDidGroupChange(syncViews), api.onDidLocationChange(syncViews), containerApi.onDidLayoutChange(syncViews)];
    return () => subscriptions.forEach((s) => s.dispose());
  }, [api, containerApi]);

  // An empty tab starts in its address field.
  useEffect(() => {
    if (!initialUrl.current && shown) refs.address.current?.focus();
  }, [shown, refs.address]);

  usePageInTab(api, params, page);

  useEffect(() => {
    if (!refs.panel.current) return;
    return registerBrowserPanel(api.id, {
      viewId: id,
      element: refs.panel.current,
      focusAddress: () => refs.address.current?.focus(),
      run: (command) => commandView(id, command),
      activate: () => api.setActive(),
    });
  }, [api, id, refs.panel, refs.address]);

  return {
    page,
    navigate: (url) => navigateView(id, url),
    run: (command) => commandView(id, command),
    openInSystem: () => {
      const url = page.url ?? params.url;
      if (url) openExternal(url);
    },
  };
}

function usePanelVisible(api: DockviewPanelApi): boolean {
  const [visible, setVisible] = useState(api.isVisible);
  useEffect(() => {
    setVisible(api.isVisible);
    const sub = api.onDidVisibilityChange((e) => setVisible(e.isVisible));
    return () => sub.dispose();
  }, [api]);
  return visible;
}

/** The page's address and icon into the params (saved with the layout), its title onto the tab. */
function usePageInTab(api: DockviewPanelApi, params: BrowserParams, page: PageState) {
  const current = useRef(params);
  current.current = params;
  useEffect(() => {
    if (page.url && page.url !== current.current.url) api.updateParameters({ ...current.current, url: page.url });
  }, [api, page.url]);
  useEffect(() => {
    // Only a new icon replaces the saved one: a restored tab keeps it until the page reports.
    if (page.favicon && page.favicon !== current.current.icon) api.updateParameters({ ...current.current, icon: page.favicon });
  }, [api, page.favicon]);
  useEffect(() => {
    const title = page.title?.trim() || hostOf(page.url);
    if (title) api.setTitle(title);
  }, [api, page.title, page.url]);
}
