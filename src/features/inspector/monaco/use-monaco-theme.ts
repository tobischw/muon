import { useEffect } from "react";
import { UI_SETTINGS, useSetting } from "@/features/preferences/store";
import { editorPrefs, FONT_SIZE } from "./options";
import { monaco } from "./setup";

/**
 * Keeps the settings-driven options of every open view up to date. Loading it also loads setup,
 * which keeps Monaco's (global) theme on the one in effect.
 */
export function useMonacoTheme(): void {
  const fontSize = useSetting<number>(UI_SETTINGS.codeFontSize, FONT_SIZE);
  const wordWrap = useSetting<boolean>(UI_SETTINGS.wordWrap, false);

  useEffect(() => {
    const options = editorPrefs(fontSize, wordWrap);
    for (const view of monaco.editor.getDiffEditors()) view.updateOptions(options);
    for (const view of monaco.editor.getEditors()) view.updateOptions(options);
  }, [fontSize, wordWrap]);
}
