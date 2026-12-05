// The context document in an editable Monaco view. Loaded lazily (Monaco is large); default export for React.lazy.
import { useEffect, useRef, useState } from "react";
import type { editor } from "monaco-editor";
import { Button } from "@/components/ui/button";
import { createModel } from "@/features/inspector/monaco/models";
import { CODE_OPTIONS } from "@/features/inspector/monaco/options";
import { monaco } from "@/features/inspector/monaco/setup";
import { useMonacoTheme } from "@/features/inspector/monaco/use-monaco-theme";

interface ContextEditorProps {
  initial: string;
  /** Resolves true once saved; the editor then closes. */
  onSave: (text: string) => Promise<boolean>;
  onClose: () => void;
}

export default function ContextEditor({ initial, onSave, onClose }: ContextEditorProps) {
  useMonacoTheme();
  const host = useRef<HTMLDivElement>(null);
  const [view, setView] = useState<editor.IStandaloneCodeEditor | null>(null);
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const save = useRef(async () => {});

  useEffect(() => {
    if (!host.current) return;
    const model = createModel("project-context.md", initial);
    const created = monaco.editor.create(host.current, {
      ...CODE_OPTIONS,
      model,
      readOnly: false,
      wordWrap: "on",
      lineNumbers: "off",
      stickyScroll: { enabled: false },
    });
    const changes = model.onDidChangeContent(() => setDirty(model.getValue() !== initial));
    const saveAction = created.addAction({
      id: "muon.projectContext.save",
      label: "Save project context",
      keybindings: [monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS],
      run: () => save.current(),
    });
    created.focus();
    setView(created);
    return () => {
      changes.dispose();
      saveAction.dispose();
      created.dispose();
      model.dispose();
    };
    // The editor is created once with the text it opened on.
  }, []);

  const saveNow = async () => {
    const model = view?.getModel();
    if (!model || saving) return;
    setSaving(true);
    const ok = await onSave(model.getValue());
    setSaving(false);
    if (ok) onClose();
  };
  // ⌘S is bound once, when the editor is created; it calls the latest save through this ref.
  useEffect(() => {
    save.current = saveNow;
  });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-9 shrink-0 items-center gap-1 border-b px-4 text-xs">
        <span className="text-muted-foreground">{dirty ? "Unsaved changes" : "Editing"}</span>
        <span className="flex-1" />
        <Button size="xs" variant="ghost" onClick={onClose} disabled={saving}>
          Cancel
        </Button>
        <Button size="xs" onClick={() => void saveNow()} disabled={saving}>
          Save
          <kbd className="font-mono text-[11px] opacity-60">⌘S</kbd>
        </Button>
      </div>
      <div ref={host} className="min-h-0 flex-1" />
    </div>
  );
}
