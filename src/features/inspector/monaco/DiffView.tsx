import { useEffect, useImperativeHandle, useRef, useState, type Ref } from "react";
import type { editor } from "monaco-editor";
import type { FileVersions } from "@/lib/protocol";
import { createModel, isModelFor, syncValue } from "./models";
import { DIFF_OPTIONS } from "./options";
import { monaco } from "./setup";
import { useMonacoTheme } from "./use-monaco-theme";

/** Moves between changes, for buttons outside the editor (F7 and Shift+F7 work inside). */
export interface DiffNavigator {
  next: () => void;
  previous: () => void;
}

export interface DiffViewProps {
  versions: FileVersions;
  /** Two columns instead of the default inline (unified) diff. */
  sideBySide?: boolean;
  navigator?: Ref<DiffNavigator>;
}

/** A read-only diff of one file; unchanged stretches fold away. */
export default function DiffView({ versions, sideBySide = false, navigator }: DiffViewProps) {
  useMonacoTheme();
  const host = useRef<HTMLDivElement>(null);
  const [view, setView] = useState<editor.IStandaloneDiffEditor | null>(null);
  const { path, original, modified } = versions;

  useEffect(() => {
    if (!host.current) return;
    const created = monaco.editor.createDiffEditor(host.current, DIFF_OPTIONS);
    // VS Code's keys for stepping through changes; Monaco gives them to its accessible viewer.
    created.addCommand(monaco.KeyCode.F7, () => created.goToDiff("next"));
    created.addCommand(monaco.KeyMod.Shift | monaco.KeyCode.F7, () => created.goToDiff("previous"));
    setView(created);
    // Dispose the editor before its models: Monaco treats the reverse order as a bug.
    return () => {
      const models = created.getModel();
      created.dispose();
      disposeModels(models);
    };
  }, []);

  useEffect(() => {
    if (!view) return;
    const current = view.getModel();
    if (current && isModelFor(current.modified, path)) {
      // New text from disk keeps the view where the reader was.
      const at = view.saveViewState();
      const changed = [syncValue(current.original, original), syncValue(current.modified, modified)];
      if (changed.some(Boolean)) view.restoreViewState(at);
      return;
    }
    view.setModel({ original: createModel(path, original), modified: createModel(path, modified) });
    disposeModels(current);
  }, [view, path, original, modified]);

  useEffect(() => {
    view?.updateOptions({ renderSideBySide: sideBySide });
  }, [view, sideBySide]);

  useImperativeHandle(
    navigator,
    () => ({ next: () => view?.goToDiff("next"), previous: () => view?.goToDiff("previous") }),
    [view],
  );

  return <div ref={host} className="h-full w-full" />;
}

function disposeModels(models: editor.IDiffEditorModel | null): void {
  models?.original.dispose();
  models?.modified.dispose();
}
