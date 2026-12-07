import { useState } from "react";
import { Lock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useSetting } from "@/features/preferences/store";
import { api } from "@/lib/api";
import type { ProviderSummary } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import {
  commandSource,
  DEFAULT_KEY_COMMAND_TTL,
  isChanged,
  isLocked,
  KEY_COMMAND_TTL_SETTING,
  rerunText,
  testResultText,
  type TestResult,
} from "./key-command";
import { useProviders } from "./store";

interface KeyCommandFieldProps {
  provider: ProviderSummary;
  autoFocus?: boolean;
  /** For a field opened before there's a command: Cancel closes it. */
  onClose?: () => void;
  onSaved?: () => void;
  className?: string;
}

/**
 * The command that prints a provider's key. It runs code, so saving it is a click (or Enter), never
 * a blur. Test runs what's in the field and shows the key only masked. The organization's locked
 * command is shown and can be tested, not changed.
 */
export function KeyCommandField({ provider, autoFocus, onClose, onSaved, className }: KeyCommandFieldProps) {
  const setKeyCommand = useProviders((s) => s.setKeyCommand);
  const ttl = useSetting<number>(KEY_COMMAND_TTL_SETTING, DEFAULT_KEY_COMMAND_TTL);
  const saved = provider.keyCommand?.command ?? "";
  const [draft, setDraft] = useState(saved);
  const [result, setResult] = useState<TestResult | null>(null);
  const [busy, setBusy] = useState(false);
  const locked = isLocked(provider);
  const changed = isChanged(draft, provider);
  const source = commandSource(provider);

  const test = async () => {
    setBusy(true);
    setResult(null);
    try {
      setResult({ ok: true, masked: await api.testKeyCommand(provider.id, draft) });
    } catch (err) {
      setResult({ ok: false, error: err instanceof Error ? err.message : String(err) });
    }
    setBusy(false);
  };

  const save = async (command: string) => {
    setBusy(true);
    const done = await setKeyCommand(provider.id, command);
    setBusy(false);
    if (!done) return;
    setResult(null);
    if (command.trim()) onSaved?.();
    else onClose?.();
  };

  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      <div className="flex items-center gap-1">
        <Input
          spellCheck={false}
          autoComplete="off"
          autoFocus={autoFocus}
          readOnly={locked}
          aria-label={`Command that prints the ${provider.name} key`}
          placeholder="op read op://Private/API/credential"
          value={draft}
          onChange={(e) => {
            setDraft(e.target.value);
            setResult(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && changed && draft.trim()) void save(draft);
            if (e.key === "Escape") setDraft(saved);
          }}
          data-consumes-escape={changed ? "" : undefined}
          className="h-8 w-96 max-w-full font-mono"
        />
        <Button variant="ghost" size="sm" disabled={busy || !draft.trim()} onClick={() => void test()}>
          Test
        </Button>
        {!locked && changed && draft.trim() && (
          <Button variant="outline" size="sm" disabled={busy} onClick={() => void save(draft)}>
            Save
          </Button>
        )}
        {!locked && saved && (
          <Button variant="ghost" size="sm" disabled={busy} onClick={() => void save("")} className="text-muted-foreground">
            Remove
          </Button>
        )}
        {!saved && onClose && (
          <Button variant="ghost" size="sm" onClick={onClose} className="text-muted-foreground">
            Cancel
          </Button>
        )}
      </div>
      {result && (
        <p role="status" className={cn("selectable text-sm break-words", result.ok ? "text-foreground" : "text-destructive")}>
          {testResultText(result)}
        </p>
      )}
      <p className="flex items-center gap-1.5 text-sm text-muted-foreground">
        {locked && <Lock aria-hidden className="size-3.5" />}
        {[source, saved ? "Used instead of a saved key" : "Prints the key; it stays in memory", rerunText(ttl)].filter(Boolean).join(" · ")}
      </p>
    </div>
  );
}
