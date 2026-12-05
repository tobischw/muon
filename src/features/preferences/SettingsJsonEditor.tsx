// The raw settings.json in an editable Monaco view, validated and completed from the specs.
// Loaded lazily (Monaco is large); default export for React.lazy.
import { useEffect, useRef, useState } from "react";
import type { editor } from "monaco-editor";
import { TriangleAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { syncValue } from "@/features/inspector/monaco/models";
import { CODE_OPTIONS } from "@/features/inspector/monaco/options";
import { monaco } from "@/features/inspector/monaco/setup";
import { useMonacoTheme } from "@/features/inspector/monaco/use-monaco-theme";
import type { Preferences } from "@/lib/protocol";
import { settingsSchema } from "./model";
import { usePreferences } from "./store";

/** A path only this editor's models use, so the schema never applies to project files named settings.json. */
const SCHEMA_FILE = "muon-preferences/settings.json";
const SCHEMA_URI = "muon://schemas/settings.json";
let nextId = 0;

export default function SettingsJsonEditor({ prefs }: { prefs: Preferences }) {
  useMonacoTheme();
  const host = useRef<HTMLDivElement>(null);
  const [view, setView] = useState<editor.IStandaloneCodeEditor | null>(null);
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  /** The file text the buffer was last in sync with. */
  const saved = useRef(prefs.text);
  const save = useRef(async () => {});

  useEffect(() => {
    if (!host.current) return;
    const uri = monaco.Uri.from({ scheme: "muon", authority: `p${++nextId}`, path: `/${SCHEMA_FILE}` });
    const model = monaco.editor.createModel(saved.current, "json", uri);
    model.updateOptions({ tabSize: 2, insertSpaces: true });
    const created = monaco.editor.create(host.current, {
      ...CODE_OPTIONS,
      model,
      readOnly: false,
      quickSuggestions: { other: "on", strings: "on", comments: "off" },
      formatOnPaste: true,
    });
    const changes = model.onDidChangeContent(() => setDirty(model.getValue() !== saved.current));
    const saveAction = created.addAction({
      id: "muon.preferences.save",
      label: "Save settings.json",
      keybindings: [monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS],
      run: () => save.current(),
    });
    setView(created);
    return () => {
      changes.dispose();
      saveAction.dispose();
      created.dispose();
      model.dispose();
    };
  }, []);

  useEffect(() => {
    monaco.json.jsonDefaults.setDiagnosticsOptions({
      validate: true,
      allowComments: false,
      trailingCommas: "error",
      enableSchemaRequest: false,
      schemas: [{ uri: SCHEMA_URI, fileMatch: [SCHEMA_FILE], schema: settingsSchema(prefs.specs) }],
    });
  }, [prefs.specs]);

  // The file changed (saved here, set from the UI, or edited elsewhere): follow it unless the
  // buffer has edits of its own.
  useEffect(() => {
    const model = view?.getModel();
    if (!model) return;
    const clean = model.getValue() === saved.current;
    saved.current = prefs.text;
    if (clean) syncValue(model, prefs.text);
    setDirty(model.getValue() !== prefs.text);
  }, [view, prefs.text]);

  const revert = () => {
    const model = view?.getModel();
    if (model) syncValue(model, saved.current);
  };

  const saveNow = async () => {
    const model = view?.getModel();
    if (!model || saving) return;
    setSaving(true);
    const ok = await usePreferences.getState().writeFile(model.getValue());
    setSaving(false);
    const text = usePreferences.getState().prefs?.text;
    if (ok && text !== undefined) {
      saved.current = text;
      syncValue(model, text);
      setDirty(false);
    }
  };
  // ⌘S is bound once, when the editor is created; it calls the latest save through this ref.
  useEffect(() => {
    save.current = saveNow;
  });

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-11 shrink-0 items-center gap-2 border-b px-4 text-sm">
        <span className="text-muted-foreground">{dirty ? "Unsaved changes" : "Saved"}</span>
        <div className="flex-1" />
        <Button variant="ghost" size="sm" onClick={revert} disabled={!dirty || saving}>
          Revert
        </Button>
        <Button size="sm" onClick={() => void saveNow()} disabled={!dirty || saving}>
          Save
          <kbd className="font-mono text-[11px] opacity-60">⌘S</kbd>
        </Button>
      </div>
      <div ref={host} className="min-h-0 flex-1" />
      {prefs.problems.length > 0 && <Problems problems={prefs.problems} />}
    </div>
  );
}

function Problems({ problems }: { problems: string[] }) {
  return (
    <section aria-label="Problems" className="max-h-40 shrink-0 overflow-y-auto border-t px-4 py-2.5">
      <ul className="flex flex-col gap-1">
        {problems.map((problem) => (
          <li key={problem} className="selectable flex items-start gap-2 text-sm text-muted-foreground">
            <TriangleAlert aria-hidden className="mt-0.5 size-3.5 shrink-0 text-status-waiting" />
            {problem}
          </li>
        ))}
      </ul>
    </section>
  );
}
