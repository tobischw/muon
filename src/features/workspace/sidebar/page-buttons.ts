// Extensions and Settings: fixed buttons at the foot of the activity bar that open their full pages,
// as the title bar's buttons do without the bar. Pure.
import { EXTENSIONS_TAB_ID, SETTINGS_TAB_ID, type TopTab } from "../tabs-store";

export interface PageButton {
  /** The top-level tab it opens, and shows as active while it's the active tab. */
  tabId: typeof EXTENSIONS_TAB_ID | typeof SETTINGS_TAB_ID;
  title: string;
  shortcut: string;
}

export const PAGE_BUTTONS: readonly PageButton[] = [
  { tabId: EXTENSIONS_TAB_ID, title: "Extensions", shortcut: "⌘⇧X" },
  { tabId: SETTINGS_TAB_ID, title: "Settings", shortcut: "⌘," },
];

/**
 * The title bar keeps its Extensions and Settings buttons unless the activity bar is on screen with
 * them: with the bar off, and on tabs without a dock (Settings, Extensions, the start screen).
 */
export function titleBarHasPageButtons(activityBarOn: boolean, activeTab: TopTab | undefined): boolean {
  return !activityBarOn || activeTab?.kind !== "project";
}
