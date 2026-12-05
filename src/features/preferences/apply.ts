import { useEffect, useLayoutEffect } from "react";
import { FONT_SIZE as CODE_FONT_SIZE } from "@/features/inspector/monaco/options";
import { usePrefersDark } from "@/hooks/use-prefers-dark";
import { UI_SETTINGS, usePreferences, useSetting } from "./store";

/** The body size index.css is designed at; rem-based sizes scale relative to it. */
const DESIGN_FONT_SIZE = 15;

/**
 * Loads settings, reloads them when the window regains focus (settings.json may have been edited
 * elsewhere), and applies the UI-side ones to the document. Mount once at the app root.
 */
export function useApplyPreferences(): void {
  const dark = usePrefersDark();
  const fontSize = useSetting<number>(UI_SETTINGS.fontSize, DESIGN_FONT_SIZE);
  const codeFontSize = useSetting<number>(UI_SETTINGS.codeFontSize, CODE_FONT_SIZE);

  useEffect(() => {
    const { load, reload } = usePreferences.getState();
    void load();
    const onFocus = () => void reload();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  // Layout effects: applied before the first paint, so there is no flash of the wrong theme or size.
  useLayoutEffect(() => {
    const root = document.documentElement;
    root.classList.toggle("dark", dark);
    root.classList.toggle("light", !dark);
    root.style.colorScheme = dark ? "dark" : "light";
  }, [dark]);

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.style.setProperty("--ui-font-size", `${fontSize}px`);
    root.style.fontSize = `${(fontSize / DESIGN_FONT_SIZE) * 100}%`;
    document.body.style.fontSize = `${fontSize}px`;
  }, [fontSize]);

  useLayoutEffect(() => {
    document.documentElement.style.setProperty("--code-font-size", `${codeFontSize}px`);
  }, [codeFontSize]);
}
