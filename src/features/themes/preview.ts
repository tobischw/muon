// Choosing a theme, and trying one before keeping it as VS Code's theme picker does: a preview
// overrides the saved theme settings until it's kept (written to settings) or dropped (the saved
// look comes back). Everything that applies a theme reads the effective values, so a preview
// repaints app colors and the editor in the same frame.
import { useMemo } from "react";
import { toast } from "sonner";
import { create } from "zustand";
import { AUTO_EDITOR_THEME, EDITOR_THEME_SETTING } from "@/features/extensions/contributions/editor-themes";
import { COLOR_THEME_SETTING, DEFAULT_COLOR_THEME } from "@/features/extensions/contributions/themes";
import { settingValue, UI_SETTINGS, usePreferences, useSetting } from "@/features/preferences/store";

export type Appearance = "system" | "light" | "dark";

/** The settings that decide how Muon looks. */
export interface ThemeSelection {
  colorTheme: string;
  editorTheme: string;
  appearance: Appearance;
}

const SETTINGS: Record<keyof ThemeSelection, { key: string; fallback: string }> = {
  colorTheme: { key: COLOR_THEME_SETTING, fallback: DEFAULT_COLOR_THEME },
  editorTheme: { key: EDITOR_THEME_SETTING, fallback: AUTO_EDITOR_THEME },
  appearance: { key: UI_SETTINGS.theme, fallback: "system" },
};

interface ThemePreviewStore {
  /** What's being tried, over the saved settings; null when nothing is. */
  preview: Partial<ThemeSelection> | null;
}

export const useThemePreview = create<ThemePreviewStore>(() => ({ preview: null }));

/** Shows `selection` in place of the saved settings; null shows the saved look again. */
export function previewTheme(selection: Partial<ThemeSelection> | null): void {
  useThemePreview.setState({ preview: selection });
}

/** The settings to write to keep `selection`: only the ones that differ from what's saved. */
export function changesToKeep(saved: ThemeSelection, selection: Partial<ThemeSelection>): [setting: string, value: string][] {
  return (Object.keys(SETTINGS) as (keyof ThemeSelection)[])
    .filter((key) => selection[key] !== undefined && selection[key] !== saved[key])
    .map((key) => [SETTINGS[key].key, selection[key]!]);
}

/**
 * The appearance setting that shows a theme variant: unchanged when it already does (so "system"
 * keeps following macOS), otherwise that mode, as picking a light theme in VS Code turns it light.
 */
export function appearanceFor(mode: "light" | "dark", saved: Appearance, systemDark: boolean): Appearance {
  const current = saved === "system" ? (systemDark ? "dark" : "light") : saved;
  return current === mode ? saved : mode;
}

export function savedSelection(): ThemeSelection {
  const read = (key: keyof ThemeSelection) => settingValue<string>(SETTINGS[key].key, SETTINGS[key].fallback);
  return { colorTheme: read("colorTheme"), editorTheme: read("editorTheme"), appearance: read("appearance") as Appearance };
}

/**
 * Saves `selection` and ends any preview. Settings are applied optimistically, so the new look
 * lands in the same render the preview ends in, with no frame of the old one.
 */
export function keepTheme(selection: Partial<ThemeSelection>): void {
  const prefs = usePreferences.getState();
  const changes = changesToKeep(savedSelection(), selection);
  const missing = changes.find(([key]) => !prefs.prefs?.specs.some((s) => s.key === key));
  if (missing) {
    toast.error("Couldn't switch the theme", { description: "Settings aren't loaded, or this engine doesn't know the setting yet." });
  } else {
    for (const [key, value] of changes) void prefs.set(key, value);
  }
  previewTheme(null);
}

/** The value in effect for one of the theme settings: the preview's, else the saved one. */
export function useThemeSetting<K extends keyof ThemeSelection>(key: K): ThemeSelection[K] {
  const saved = useSetting<string>(SETTINGS[key].key, SETTINGS[key].fallback) as ThemeSelection[K];
  const previewed = useThemePreview((s) => s.preview?.[key]);
  return previewed ?? saved;
}

/** The saved theme settings, ignoring any preview. */
export function useSavedSelection(): ThemeSelection {
  const colorTheme = useSetting<string>(SETTINGS.colorTheme.key, SETTINGS.colorTheme.fallback);
  const editorTheme = useSetting<string>(SETTINGS.editorTheme.key, SETTINGS.editorTheme.fallback);
  const appearance = useSetting<string>(SETTINGS.appearance.key, SETTINGS.appearance.fallback) as Appearance;
  return useMemo(() => ({ colorTheme, editorTheme, appearance }), [colorTheme, editorTheme, appearance]);
}
