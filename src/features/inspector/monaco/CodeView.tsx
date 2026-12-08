import { useEffect, useRef, useState } from "react";
import type { editor } from "monaco-editor";
import { createModel, isModelFor, syncValue } from "./models";
import { CODE_OPTIONS } from "./options";
import { monaco } from "./setup";
import { useMonacoTheme } from "./use-monaco-theme";

/** A line to reveal and highlight; columns are 1-based, `endColumn` exclusive. */
export interface CodeTarget {
  line: number;
  startColumn?: number;
  endColumn?: number;
}

export interface CodeViewProps {
  path: string;
  value: string;
  /** Revealed (centered) and highlighted whenever a new target is passed. */
  target?: CodeTarget | null;
}

/** A read-only view of one file. */
export default function CodeView({ path, value, target }: CodeViewProps) {
  useMonacoTheme();
  const host = useRef<HTMLDivElement>(null);
  const [view, setView] = useState<editor.IStandaloneCodeEditor | null>(null);

  useEffect(() => {
    if (!host.current) return;
    const created = monaco.editor.create(host.current, { ...CODE_OPTIONS, model: null });
    setView(created);
    return () => {
      const model = created.getModel();
      created.dispose();
      model?.dispose();
    };
  }, []);

  useEffect(() => {
    if (!view) return;
    const current = view.getModel();
    if (current && isModelFor(current, path)) {
      // New text from disk keeps the view where the reader was.
      const at = view.saveViewState();
      if (syncValue(current, value)) view.restoreViewState(at);
      return;
    }
    view.setModel(createModel(path, value));
    current?.dispose();
  }, [view, path, value]);

  useEffect(() => {
    if (!view || !target) return;
    return revealTarget(view, target);
  }, [view, path, target]);

  return <div ref={host} className="h-full w-full" />;
}

/** Centers the target line, tints it, and selects its column range; returns the undo. */
function revealTarget(view: editor.IStandaloneCodeEditor, { line, startColumn, endColumn }: CodeTarget): () => void {
  const highlight = view.createDecorationsCollection([
    { range: new monaco.Range(line, 1, line, 1), options: { isWholeLine: true, className: "rangeHighlight" } },
  ]);
  view.revealLineInCenter(line);
  view.setSelection(new monaco.Range(line, startColumn ?? 1, line, endColumn ?? startColumn ?? 1));
  return () => highlight.clear();
}
