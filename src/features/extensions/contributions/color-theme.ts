// Choosing and applying themes. Every theme, Muon's own included (`muon.themes`), is a
// contribution and goes through the same path; index.css only covers the moments before one loads.
import { useLayoutEffect, useMemo, useRef } from "react";
import { keepTheme, useThemeSetting } from "@/features/themes/preview";
import { usePrefersDark } from "@/hooks/use-prefers-dark";
import type { EditorThemeContribution, ThemeContribution } from "@/lib/protocol";
import { useExtensions } from "../store";
import { useEditorTheme } from "./editor-theme";
import { AUTO_EDITOR_THEME, resolveEditorTheme } from "./editor-themes";
import { editorPalette, themeToShow, themeVariant, tokenProperties, type ShownTheme } from "./themes";

const NO_EDITOR_THEMES: EditorThemeContribution[] = [];

/** Saves the `appearance.colorTheme` setting. */
export function selectColorTheme(id: string): void {
  keepTheme({ colorTheme: id });
}

/** Saves the `editor.theme` setting: "auto" or a contributed theme's id. */
export function selectEditorTheme(id: string): void {
  keepTheme({ editorTheme: id });
}

/**
 * Applies the color theme's tokens to the document and publishes the editor theme for Monaco.
 * Both happen before the first paint after a change (Monaco follows synchronously), so app and
 * editor never show a frame apart. Mount once.
 */
export function useApplyThemes(): void {
  const dark = usePrefersDark();
  const colorThemeId = useThemeSetting("colorTheme");
  const editorThemeId = useThemeSetting("editorTheme");
  const theme = useShownTheme(useExtensions((s) => s.contributions?.themes ?? null), colorThemeId);
  const contributedEditorThemes = useExtensions((s) => s.contributions?.editorThemes ?? null);
  const editorThemes = contributedEditorThemes ?? NO_EDITOR_THEMES;
  const editorChoice = useShownTheme(contributedEditorThemes, editorThemeId === AUTO_EDITOR_THEME ? null : editorThemeId)?.id ?? AUTO_EDITOR_THEME;
  const variant = themeVariant(theme, dark);

  const editorTheme = useMemo(
    () => resolveEditorTheme({ choice: editorChoice, editorThemes, dark, colorThemeId: theme?.id ?? null, palette: editorPalette(variant) }),
    [editorChoice, editorThemes, dark, theme, variant],
  );

  useLayoutEffect(() => {
    const root = document.documentElement;
    const properties = tokenProperties(variant);
    for (const [name, value] of properties) root.style.setProperty(name, value);
    useEditorTheme.setState({ active: editorTheme });
    return () => {
      for (const [name] of properties) root.style.removeProperty(name);
    };
  }, [variant, editorTheme]);
}

/** The contributed theme to show for `selected`, holding the current one while it's on its way (see `themeToShow`). */
function useShownTheme<T extends ThemeContribution | EditorThemeContribution>(contributions: readonly T[] | null, selected: string | null): T | undefined {
  const shown = useRef<ShownTheme<T> | null>(null);
  shown.current = themeToShow(contributions, selected, shown.current);
  return shown.current.theme;
}
