// Muon's own color and editor themes as the engine contributes them from the bundled
// `muon.themes`, so harness pages (Monaco included) get the app's palette in both modes.
import type { EditorThemeContribution, JsonValue, ThemeAppearance, ThemeContribution } from "@/lib/protocol";
import manifest from "../../src-tauri/resources/extensions/muon.themes/muon-extension.json";
import muonDark from "../../src-tauri/resources/extensions/muon.themes/editor/muon-dark.json";
import muonLight from "../../src-tauri/resources/extensions/muon.themes/editor/muon-light.json";

const EXTENSION = "muon.themes";
const EDITOR_FILES: Record<string, JsonValue> = { "muon-dark": muonDark as JsonValue, "muon-light": muonLight as JsonValue };

/** The manifest's contributions as declared, before the engine qualifies their ids. */
const { themes, editorThemes } = manifest.contributes as unknown as {
  themes: Omit<ThemeContribution, "extensionId">[];
  editorThemes: { id: string; title: string; appearance: ThemeAppearance }[];
};

export const THEMES: ThemeContribution[] = themes.map((theme) => ({ ...theme, id: `${EXTENSION}/${theme.id}`, extensionId: EXTENSION }));

export const EDITOR_THEMES: EditorThemeContribution[] = editorThemes
  .filter((theme) => theme.id in EDITOR_FILES)
  .map((theme) => ({ ...theme, id: `${EXTENSION}/${theme.id}`, extensionId: EXTENSION, format: "monaco", theme: EDITOR_FILES[theme.id] }));
