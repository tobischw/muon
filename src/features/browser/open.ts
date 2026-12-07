// Opening links: in a browser tab in the dock, or in the system's browser, per `links.openIn`.
import { askMainWindow } from "@/features/popout/requests";
import { isMainWindow } from "@/features/popout/window-mode";
import { settingValue, UI_SETTINGS } from "@/features/preferences/store";
import { openPanel } from "@/features/workspace/open";
import { projectOf, useTabs } from "@/features/workspace/tabs-store";
import { openExternal } from "@/lib/os";
import { linksOpenIn, linkTarget } from "./links";

/**
 * Opens a link where the setting says. `metaKey` (⌘-click) always means the system browser;
 * links that aren't web pages (mailto:, tel:) always go to the system.
 */
export function openLink(url: string, options: { metaKey?: boolean } = {}): void {
  const target = linkTarget(url, linksOpenIn(settingValue(UI_SETTINGS.linksOpenIn, "muon")), options.metaKey);
  if (target === "muon") openBrowser(url);
  else if (target === "system") openExternal(url);
}

/**
 * Opens a browser tab in the dock on screen, on `url` or blank. A page already open on `url` is
 * focused instead. Settings and the start screen have no dock, so it goes to a project's tab;
 * with none open, a link goes to the system browser. Pages are webviews of the main window, so
 * from a pop-out they open there.
 */
export function openBrowser(url?: string): void {
  if (!isMainWindow()) {
    askMainWindow({ type: "openBrowser", url });
    return;
  }
  const tabs = useTabs.getState();
  if (!projectOf(tabs.tabs.find((t) => t.id === tabs.activeTabId))) {
    const project = tabs.tabs.find((t) => t.kind === "project");
    if (!project) {
      if (url) openExternal(url);
      return;
    }
    tabs.activate(project.id);
  }
  openPanel({ kind: "browser", url: url && new URL(url).href }, { keep: true });
}
