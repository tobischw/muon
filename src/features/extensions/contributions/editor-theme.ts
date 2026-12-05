// The editor theme in effect, published for Monaco. Kept apart from the extensions store so the
// editor chunk depends on nothing else.
import { create } from "zustand";
import type { ResolvedEditorTheme } from "./editor-themes";

interface EditorThemeStore {
  /** Null until the first theme is resolved; Monaco keeps its own default until then. */
  active: ResolvedEditorTheme | null;
}

export const useEditorTheme = create<EditorThemeStore>(() => ({ active: null }));
