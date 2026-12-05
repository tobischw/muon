// Settings open in their own top-level tab, next to the projects.
import { create } from "zustand";
import { useTabs } from "@/features/workspace/tabs-store";

/** The settings category on screen. Lives here so other features can open Settings at one. */
export const useSettingsSection = create<{ section: string | null; highlight: { id: string; n: number } | null }>(() => ({
  section: null,
  highlight: null,
}));

export function openPreferences(): void {
  useTabs.getState().openSettings();
}

/** Opens Settings at a category, e.g. "Providers" from a model picker's "Add key". */
export function openPreferencesAt(section: string, highlight?: string): void {
  useSettingsSection.setState((s) => ({
    section,
    // `n` changes on every request, so opening the same item twice highlights it again.
    highlight: highlight ? { id: highlight, n: (s.highlight?.n ?? 0) + 1 } : null,
  }));
  openPreferences();
}
