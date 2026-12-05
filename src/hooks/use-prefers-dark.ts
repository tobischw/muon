import { useSyncExternalStore } from "react";
import { useThemeSetting } from "@/features/themes/preview";

// Asked for on first use, not at import: importing this stays safe where there is no matchMedia (jsdom).
const query = () => window.matchMedia("(prefers-color-scheme: dark)");

function subscribe(onChange: () => void) {
  const media = query();
  media.addEventListener("change", onChange);
  return () => media.removeEventListener("change", onChange);
}

/** Whether the app is dark: the `appearance.theme` setting (or the theme being previewed), or the OS appearance for "system". */
export function usePrefersDark(): boolean {
  const theme = useThemeSetting("appearance");
  const systemDark = useSystemDark();
  if (theme === "dark") return true;
  if (theme === "light") return false;
  return systemDark;
}

/** Whether macOS is in dark mode, whatever the app's own setting. */
export function useSystemDark(): boolean {
  return useSyncExternalStore(subscribe, () => query().matches);
}
