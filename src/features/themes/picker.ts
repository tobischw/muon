// The quick theme picker's rows, as VS Code lists them: grouped Light and Dark, the current one
// checked, each row the settings it would show. Pure.
import { AUTO_EDITOR_THEME } from "@/features/extensions/contributions/editor-themes";
import type { EditorThemeContribution, ThemeAppearance, ThemeContribution } from "@/lib/protocol";
import { appearanceFor, type ThemeSelection } from "./preview";

export type PickerKind = "colorTheme" | "editorTheme";

export interface PickerRow {
  /** Unique within the picker; what the palette highlights. */
  value: string;
  label: string;
  /** Null for rows above the groups (the editor picker's Auto). */
  group: ThemeAppearance | null;
  /** What choosing it saves, and what highlighting it previews. */
  selection: Partial<ThemeSelection>;
  checked: boolean;
}

/** Each color theme once per variant it has, so a theme with both appears under Light and Dark. */
export function colorThemeRows(themes: readonly ThemeContribution[], saved: ThemeSelection, systemDark: boolean): PickerRow[] {
  const savedDark = saved.appearance === "system" ? systemDark : saved.appearance === "dark";
  return (["light", "dark"] as const).flatMap((mode) =>
    themes
      .filter((theme) => theme[mode] !== null)
      .map((theme) => ({
        value: `${mode} ${theme.id}`,
        label: theme.title,
        group: mode,
        selection: { colorTheme: theme.id, appearance: appearanceFor(mode, saved.appearance, systemDark) },
        checked: theme.id === saved.colorTheme && (mode === "dark") === savedDark,
      })),
  );
}

/** Auto first, then each editor theme under its appearance. */
export function editorThemeRows(themes: readonly EditorThemeContribution[], saved: ThemeSelection): PickerRow[] {
  const auto: PickerRow = {
    value: AUTO_EDITOR_THEME,
    label: "Auto",
    group: null,
    selection: { editorTheme: AUTO_EDITOR_THEME },
    checked: saved.editorTheme === AUTO_EDITOR_THEME,
  };
  const grouped = (["light", "dark"] as const).flatMap((mode) =>
    themes
      .filter((theme) => theme.appearance === mode)
      .map((theme) => ({ value: theme.id, label: theme.title, group: mode, selection: { editorTheme: theme.id }, checked: theme.id === saved.editorTheme })),
  );
  // A chosen theme whose extension is off shows as Auto, which is what's in effect.
  if (!grouped.some((row) => row.checked)) auto.checked = true;
  return [auto, ...grouped];
}

/** What to preview while `highlighted` is highlighted: its row's settings, or the saved look for other rows. */
export function previewFor(rows: readonly PickerRow[], highlighted: string): Partial<ThemeSelection> | null {
  return rows.find((row) => row.value === highlighted)?.selection ?? null;
}

/** The row to highlight when the picker opens: the current theme. */
export function initialRow(rows: readonly PickerRow[]): string | undefined {
  return rows.find((row) => row.checked)?.value;
}
