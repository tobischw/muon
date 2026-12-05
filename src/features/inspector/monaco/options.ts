import type { editor } from "monaco-editor";
import { settingValue, UI_SETTINGS } from "@/features/preferences/store";

export const FONT_FAMILY = '"Geist Mono", ui-monospace, "SF Mono", Menlo, monospace';
export const FONT_SIZE = 13.5;
const LINE_HEIGHT_RATIO = 22 / 13.5;

/** The options that follow settings (`appearance.codeFontSize`, `editor.wordWrap`). */
export interface EditorPrefs {
  fontSize: number;
  lineHeight: number;
  wordWrap: "on" | "off";
}

export function editorPrefs(fontSize: number, wordWrap: boolean): EditorPrefs {
  return { fontSize, lineHeight: Math.round(fontSize * LINE_HEIGHT_RATIO), wordWrap: wordWrap ? "on" : "off" };
}

function currentPrefs(): EditorPrefs {
  return editorPrefs(settingValue<number>(UI_SETTINGS.codeFontSize, FONT_SIZE), settingValue<boolean>(UI_SETTINGS.wordWrap, false));
}

/**
 * Adds the settings-driven options as getters, so a view gets the current values when it is
 * created (spreading or reading the options calls them). Live views are updated by useMonacoTheme.
 */
function withPrefs<T extends object>(options: T): T & EditorPrefs {
  const live = (pick: keyof EditorPrefs): PropertyDescriptor => ({ enumerable: true, get: () => currentPrefs()[pick] });
  return Object.defineProperties(options, {
    fontSize: live("fontSize"),
    lineHeight: live("lineHeight"),
    wordWrap: live("wordWrap"),
  }) as T & EditorPrefs;
}

const BASE_OPTIONS = {
  readOnly: true,
  automaticLayout: true,
  fixedOverflowWidgets: true,
  fontFamily: FONT_FAMILY,
  fontLigatures: false,
  minimap: { enabled: false },
  smoothScrolling: true,
  cursorSmoothCaretAnimation: "on",
  roundedSelection: true,
  renderLineHighlight: "line",
  padding: { top: 10, bottom: 10 },
  scrollBeyondLastLine: false,
  overviewRulerBorder: false,
  overviewRulerLanes: 0,
  hideCursorInOverviewRuler: true,
  scrollbar: { verticalScrollbarSize: 8, horizontalScrollbarSize: 8, useShadows: false },
  folding: true,
  showFoldingControls: "mouseover",
  foldingHighlight: false,
  guides: { bracketPairs: false, indentation: true },
  bracketPairColorization: { enabled: false },
  stickyScroll: { enabled: true },
  lineNumbersMinChars: 3,
  glyphMargin: false,
} satisfies editor.IStandaloneEditorConstructionOptions;

export const CODE_OPTIONS = withPrefs({ ...BASE_OPTIONS }) satisfies editor.IStandaloneEditorConstructionOptions;

export const DIFF_OPTIONS = withPrefs({
  ...BASE_OPTIONS,
  renderSideBySide: false,
  useInlineViewWhenSpaceIsLimited: true,
  hideUnchangedRegions: { enabled: true, contextLineCount: 3, minimumLineCount: 4, revealLineCount: 20 },
  renderOverviewRuler: false,
  ignoreTrimWhitespace: false,
  renderIndicators: true,
  renderMarginRevertIcon: false,
  renderGutterMenu: false,
  diffWordWrap: "inherit",
}) satisfies editor.IStandaloneDiffEditorConstructionOptions;
