import { UI_SETTINGS, usePreferences, useSetting } from "@/features/preferences/store";

/** Side by side or inline, remembered for every diff (`editor.diffSideBySide`). */
export function useDiffLayout(): [sideBySide: boolean, toggle: () => void] {
  const sideBySide = useSetting<boolean>(UI_SETTINGS.diffSideBySide, true);
  const toggle = () => void usePreferences.getState().set(UI_SETTINGS.diffSideBySide, !sideBySide);
  return [sideBySide, toggle];
}
