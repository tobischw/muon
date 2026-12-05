// Bundles Monaco locally (no CDN) so the editor works offline inside Tauri, and configures it
// once: workers, the editor theme in effect, and quiet defaults for a read-only viewer.
import * as monaco from "monaco-editor";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import CssWorker from "monaco-editor/language/css/css.worker?worker";
import HtmlWorker from "monaco-editor/language/html/html.worker?worker";
import JsonWorker from "monaco-editor/language/json/json.worker?worker";
import TsWorker from "monaco-editor/language/typescript/ts.worker?worker";
import { FONT_FAMILY, FONT_SIZE } from "./options";
import { useEditorTheme } from "@/features/extensions/contributions/editor-theme";
import "./monaco.css";

self.MonacoEnvironment = {
  getWorker(_id: string, label: string) {
    switch (label) {
      case "json":
        return new JsonWorker();
      case "css":
      case "scss":
      case "less":
        return new CssWorker();
      case "html":
      case "handlebars":
      case "razor":
        return new HtmlWorker();
      case "typescript":
      case "javascript":
        return new TsWorker();
      default:
        return new EditorWorker();
    }
  },
};

// Synchronously, not in an effect: the app's colors change before the next paint, so the editor's must too.
function applyEditorTheme(theme: ReturnType<typeof useEditorTheme.getState>["active"]) {
  if (!theme) return;
  monaco.editor.defineTheme(theme.name, theme.data);
  monaco.editor.setTheme(theme.name);
}
applyEditorTheme(useEditorTheme.getState().active);
useEditorTheme.subscribe((state, previous) => {
  if (state.active !== previous.active) applyEditorTheme(state.active);
});

// Files are shown out of their project, so type errors would be noise (and wasted worker time).
const noDiagnostics = { noSemanticValidation: true, noSyntaxValidation: true };
monaco.typescript.typescriptDefaults.setDiagnosticsOptions(noDiagnostics);
monaco.typescript.javascriptDefaults.setDiagnosticsOptions(noDiagnostics);

// Monaco measures glyphs when an editor is created; measure again once the bundled font is in.
void Promise.all([
  document.fonts.load(`400 ${FONT_SIZE}px ${FONT_FAMILY}`),
  document.fonts.load(`500 ${FONT_SIZE}px ${FONT_FAMILY}`),
]).then(() => monaco.editor.remeasureFonts());

// Monaco cancels in-flight work (diffs, tokenizing, hovers) when a view or model goes away and,
// like VS Code, expects the host to drop those rejections instead of reporting them.
window.addEventListener("unhandledrejection", (event) => {
  if (isCancellation(event.reason)) event.preventDefault();
});

function isCancellation(reason: unknown): boolean {
  return reason instanceof Error && reason.name === "Canceled" && reason.message === "Canceled";
}

export { monaco };
