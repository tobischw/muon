import { describe, expect, it } from "vitest";
import { EXTENSIONS_TAB_ID, SETTINGS_TAB_ID, type TopTab } from "../tabs-store";
import { PAGE_BUTTONS, titleBarHasPageButtons } from "./page-buttons";

const project: TopTab = { id: "project:p", kind: "project", projectId: "p" };
const settings: TopTab = { id: SETTINGS_TAB_ID, kind: "settings" };

describe("page buttons", () => {
  it("open Extensions and Settings, with their shortcuts", () => {
    expect(PAGE_BUTTONS.map((b) => [b.tabId, b.title, b.shortcut])).toEqual([
      [EXTENSIONS_TAB_ID, "Extensions", "⌘⇧X"],
      [SETTINGS_TAB_ID, "Settings", "⌘,"],
    ]);
  });

  it("move out of the title bar only where the activity bar shows them", () => {
    expect(titleBarHasPageButtons(true, project)).toBe(false);
    expect(titleBarHasPageButtons(false, project)).toBe(true);
    expect(titleBarHasPageButtons(true, settings)).toBe(true);
    expect(titleBarHasPageButtons(true, undefined)).toBe(true);
  });
});
