// A Monaco JSON editor for one provider file. Loaded lazily (Monaco is large); default export for React.lazy.
import { useEffect, useEffectEvent, useRef } from "react";
import { CODE_OPTIONS } from "@/features/inspector/monaco/options";
import { monaco } from "@/features/inspector/monaco/setup";
import { useMonacoTheme } from "@/features/inspector/monaco/use-monaco-theme";

let nextId = 0;

interface ProviderJsonEditorProps {
  /** The starting text; read once, when the editor is created. */
  initial: string;
  onChange: (text: string) => void;
  /** ⌘Enter. */
  onSubmit: () => void;
}

export default function ProviderJsonEditor({ initial, onChange, onSubmit }: ProviderJsonEditorProps) {
  useMonacoTheme();
  const host = useRef<HTMLDivElement>(null);
  const seed = useRef(initial);
  const changed = useEffectEvent(onChange);
  const submit = useEffectEvent(onSubmit);

  useEffect(() => {
    if (!host.current) return;
    // A path of its own, so settings.json's schema never applies here.
    const uri = monaco.Uri.from({ scheme: "muon", authority: `provider${++nextId}`, path: "/provider.json" });
    const model = monaco.editor.createModel(seed.current, "json", uri);
    model.updateOptions({ tabSize: 2, insertSpaces: true });
    const view = monaco.editor.create(host.current, {
      ...CODE_OPTIONS,
      model,
      readOnly: false,
      formatOnPaste: true,
      stickyScroll: { enabled: false },
      // The dialog is transformed, which would offset Monaco's position: fixed widgets.
      fixedOverflowWidgets: false,
    });
    const changes = model.onDidChangeContent(() => changed(model.getValue()));
    const install = view.addAction({
      id: "muon.providers.install",
      label: "Install provider",
      keybindings: [monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter],
      run: () => submit(),
    });
    view.focus();
    return () => {
      changes.dispose();
      install.dispose();
      view.dispose();
      model.dispose();
    };
  }, []);

  return <div ref={host} className="h-full" />;
}
