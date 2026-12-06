// settings.json, as the engine reports it. Every mutation returns the full new state; edits from
// the UI are applied optimistically and rolled back if the engine refuses them.
import { toast } from "sonner";
import { create } from "zustand";
import { api } from "@/lib/api";
import type { JsonValue, Preferences } from "@/lib/protocol";
import { readAs, withValue } from "./model";

interface PreferencesStore {
  prefs: Preferences | null;
  /** Why the last load failed, or null. */
  error: string | null;
  loading: boolean;
  /** Loads once; later calls are no-ops. */
  load: () => Promise<void>;
  reload: () => Promise<void>;
  /** Sets one setting; `null` resets it to its default. */
  set: (key: string, value: JsonValue | null) => Promise<void>;
  /** Replaces the whole file; resolves false (after a toast) if the engine rejects it. */
  writeFile: (text: string) => Promise<boolean>;
}

function message(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

// Responses can arrive out of order; only the latest request's result is applied (it reflects
// every earlier change).
let latestRequest = 0;
/** Writes not answered yet; a reload waits for them, or it could read the file from before. */
let writing = 0;

export const usePreferences = create<PreferencesStore>()((set, get) => {
  const apply = (request: number, prefs: Preferences) => {
    if (request === latestRequest) set({ prefs, error: null });
  };

  return {
    prefs: null,
    error: null,
    loading: false,

    load: async () => {
      if (get().prefs || get().loading) return;
      await get().reload();
    },

    reload: async () => {
      const request = ++latestRequest;
      set({ loading: true });
      try {
        apply(request, await api.preferences());
      } catch (err) {
        if (request === latestRequest) set({ error: message(err) });
      } finally {
        set({ loading: false });
      }
    },

    set: async (key, value) => {
      const before = get().prefs;
      const spec = before?.specs.find((s) => s.key === key);
      if (!before || !spec) return;
      const previous = before.values[key];
      set({ prefs: withValue(before, key, value ?? spec.default) });
      const request = ++latestRequest;
      writing++;
      try {
        apply(request, await api.setPreference(key, value));
      } catch (err) {
        const current = get().prefs;
        if (current) set({ prefs: withValue(current, key, previous) });
        toast.error(`Couldn't save “${spec.title}”`, { description: message(err) });
      } finally {
        writing--;
      }
    },

    writeFile: async (text) => {
      const request = ++latestRequest;
      writing++;
      try {
        apply(request, await api.writePreferencesFile(text));
        return true;
      } catch (err) {
        toast.error("Couldn't save settings.json", { description: message(err) });
        return false;
      } finally {
        writing--;
      }
    },
  };
});

const RELOAD_DELAY_MS = 150;
let reloadTimer: ReturnType<typeof setTimeout> | undefined;

/**
 * Reloads settings once things are quiet: a burst of calls (a dev folder saving several files)
 * loads once, and never while a write is unanswered.
 */
export function reloadPreferencesSoon(): void {
  clearTimeout(reloadTimer);
  reloadTimer = setTimeout(() => {
    if (writing > 0) reloadPreferencesSoon();
    else void usePreferences.getState().reload();
  }, RELOAD_DELAY_MS);
}

/** The effective value of a setting, or `fallback` until loaded (or if the type doesn't match). */
export function useSetting<T extends JsonValue>(key: string, fallback: T): T {
  return usePreferences((s) => readAs(s.prefs?.values[key], fallback));
}

/** The same, read once outside React. */
export function settingValue<T extends JsonValue>(key: string, fallback: T): T {
  return readAs(usePreferences.getState().prefs?.values[key], fallback);
}

// ---- Settings the UI applies itself (appliesTo: "ui") -------------------------

export const UI_SETTINGS = {
  theme: "appearance.theme",
  uiFont: "appearance.uiFont",
  fontSize: "appearance.fontSize",
  codeFontSize: "appearance.codeFontSize",
  wordWrap: "editor.wordWrap",
  diffSideBySide: "editor.diffSideBySide",
  nativeNotifications: "notifications.native",
  collapseRevisions: "chat.collapseRevisions",
  groupRepeatedTools: "chat.groupRepeatedTools",
  previewAssociations: "preview.associations",
  activityBar: "workspace.activityBar",
  linksOpenIn: "links.openIn",
} as const;

/** Whether to show OS notifications. On until settings load. */
export function nativeNotificationsEnabled(): boolean {
  return settingValue<boolean>(UI_SETTINGS.nativeNotifications, true);
}
