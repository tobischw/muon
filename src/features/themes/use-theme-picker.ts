import { useEffect, useMemo, useState } from "react";
import { useExtensions } from "@/features/extensions/store";
import { useSystemDark } from "@/hooks/use-prefers-dark";
import type { EditorThemeContribution, ThemeContribution } from "@/lib/protocol";
import { colorThemeRows, editorThemeRows, initialRow, previewFor, type PickerKind, type PickerRow } from "./picker";
import { keepTheme, previewTheme, useSavedSelection } from "./preview";

const NO_THEMES: ThemeContribution[] = [];
const NO_EDITOR_THEMES: EditorThemeContribution[] = [];
const NO_ROWS: PickerRow[] = [];

export interface ThemePicker {
  rows: PickerRow[];
  /** For the palette's Command root: which row is highlighted, which is the one previewed. */
  highlighted: string;
  highlight: (value: string) => void;
  /** Keeps the row's theme. */
  choose: (row: PickerRow) => void;
}

/**
 * The quick theme picker's state while `kind` is open (null when it isn't): the highlighted row
 * is previewed at once, and closing without choosing brings the saved look back.
 */
export function useThemePicker(kind: PickerKind | null): ThemePicker {
  const themes = useExtensions((s) => s.contributions?.themes ?? NO_THEMES);
  const editorThemes = useExtensions((s) => s.contributions?.editorThemes ?? NO_EDITOR_THEMES);
  const saved = useSavedSelection();
  const systemDark = useSystemDark();
  const rows = useMemo(() => {
    if (kind === "colorTheme") return colorThemeRows(themes, saved, systemDark);
    if (kind === "editorTheme") return editorThemeRows(editorThemes, saved);
    return NO_ROWS;
  }, [kind, themes, editorThemes, saved, systemDark]);
  // Opens on the current theme, worked out while rendering so the palette never highlights
  // (and previews) its first row in between.
  const [moved, setMoved] = useState<{ kind: PickerKind; value: string } | null>(null);
  const highlighted = moved?.kind === kind ? moved.value : (initialRow(rows) ?? "");

  // Closing or switching without choosing drops the preview (choosing already ended it), and the
  // next opening starts on the current theme again.
  useEffect(
    () => () => {
      previewTheme(null);
      setMoved(null);
    },
    [kind],
  );

  return {
    rows,
    highlighted,
    highlight: (value) => {
      if (kind) setMoved({ kind, value });
      previewTheme(previewFor(rows, value));
    },
    choose: (row) => keepTheme(row.selection),
  };
}
