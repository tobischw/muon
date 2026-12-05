// The `workspace.activityBar` setting: the activity bar and primary sidebar, on by default.
import { settingValue, UI_SETTINGS, useSetting } from "@/features/preferences/store";

export function useActivityBarOn(): boolean {
  return useSetting<boolean>(UI_SETTINGS.activityBar, true);
}

export function activityBarOn(): boolean {
  return settingValue<boolean>(UI_SETTINGS.activityBar, true);
}
