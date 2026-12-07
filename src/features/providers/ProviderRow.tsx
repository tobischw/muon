import { useEffect, useState } from "react";
import { Check, ChevronRight, CircleDashed, Laptop, SquareTerminal, Terminal, type LucideIcon } from "lucide-react";
import { Collapse } from "@/components/Collapse";
import { Button } from "@/components/ui/button";
import { FromExtensionLink } from "@/features/extensions/FromExtensionLink";
import type { KeyStatus, ModelInfo, ProviderLimits, ProviderSummary } from "@/lib/protocol";
import { revealInFinder } from "@/lib/os";
import { cn } from "@/lib/utils";
import { takesKeyCommand } from "./key-command";
import { KeyCommandField } from "./KeyCommandField";
import { KeyField } from "./KeyField";
import { hasLimits } from "./limits";
import { ProviderLimitsList } from "./ProviderLimitsList";
import { formatTokens } from "@/lib/format";
import { keyStatusLabel } from "./model";
import { useProviders } from "./store";

const KEY_GLYPH: Record<KeyStatus, LucideIcon> = {
  saved: Check,
  env: Terminal,
  command: SquareTerminal,
  missing: CircleDashed,
  notNeeded: Laptop,
};

/**
 * One provider: name and protocol, where its key comes from, the key field or the command that
 * prints the key, what is left, and its models on demand.
 */
export function ProviderRow({ provider, limits }: { provider: ProviderSummary; limits?: ProviderLimits }) {
  const [open, setOpen] = useState(false);
  const [addingCommand, setAddingCommand] = useState(false);
  const broken = provider.error !== null;
  const hasCommand = provider.keyCommand !== undefined;
  const commandShown = takesKeyCommand(provider) && (hasCommand || addingCommand);

  return (
    <li className="flex flex-col gap-2 py-3">
      <div className="flex items-center gap-3">
        <button
          type="button"
          aria-expanded={open}
          disabled={broken}
          onClick={() => setOpen(!open)}
          className="-ml-1 flex min-w-0 flex-1 items-center gap-2 rounded-md px-1 text-left outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
        >
          <ChevronRight className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", open && "rotate-90", broken && "invisible")} />
          <span className="truncate font-medium">{provider.name}</span>
          <code className="shrink-0 font-mono text-[11px] text-muted-foreground">{provider.api}</code>
        </button>
        {provider.extensionId && <FromExtensionLink extensionId={provider.extensionId} />}
        {!broken && <KeyStatusText status={provider.keyStatus} keyEnv={provider.keyEnv} />}
      </div>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 pl-5.5">
        {broken && <p className="selectable min-w-0 flex-1 text-sm break-words text-destructive">{provider.error}</p>}
        {!broken && provider.keyStatus !== "notNeeded" && !commandShown && <KeyField provider={provider} className="w-80" />}
        {takesKeyCommand(provider) && !commandShown && (
          <Button variant="ghost" size="xs" onClick={() => setAddingCommand(true)} className="text-muted-foreground">
            Key from a command…
          </Button>
        )}
        {provider.path && <FileActions id={provider.id} path={provider.path} builtIn={provider.builtIn} />}
      </div>
      {commandShown && (
        <KeyCommandField
          key={provider.keyCommand?.command ?? ""}
          provider={provider}
          autoFocus={addingCommand && !hasCommand}
          onClose={() => setAddingCommand(false)}
          onSaved={() => setAddingCommand(false)}
          className="pl-5.5"
        />
      )}
      {!broken && hasLimits(limits) && <ProviderLimitsList limits={limits} />}
      <Collapse open={open}>
        <ModelList models={provider.models} />
      </Collapse>
    </li>
  );
}

function KeyStatusText({ status, keyEnv }: { status: KeyStatus; keyEnv: string | null }) {
  const Glyph = KEY_GLYPH[status];
  return (
    <span className={cn("flex shrink-0 items-center gap-1.5 text-sm", status === "missing" ? "text-muted-foreground" : "text-foreground")}>
      <Glyph aria-hidden className="size-3.5" />
      {keyStatusLabel(status, keyEnv)}
    </span>
  );
}

/** For user files: reveal it, or remove it (asks once more first; it deletes the file). */
function FileActions({ id, path, builtIn }: { id: string; path: string; builtIn: boolean }) {
  const remove = useProviders((s) => s.remove);
  const [confirming, setConfirming] = useState(false);

  useEffect(() => {
    if (!confirming) return;
    const timer = setTimeout(() => setConfirming(false), 3000);
    return () => clearTimeout(timer);
  }, [confirming]);

  // Removing a file that overrides a built-in brings the built-in back.
  const removeLabel = builtIn ? "Reset to built-in" : "Remove";

  return (
    <span className="flex items-center gap-1">
      <Button variant="ghost" size="xs" onClick={() => revealInFinder(path)} className="text-muted-foreground">
        Reveal file
      </Button>
      <Button
        variant={confirming ? "destructive" : "ghost"}
        size="xs"
        onClick={() => (confirming ? void remove(id) : setConfirming(true))}
        className={cn(!confirming && "text-muted-foreground")}
      >
        {confirming ? "Click to confirm" : removeLabel}
      </Button>
    </span>
  );
}

function ModelList({ models }: { models: ModelInfo[] }) {
  if (models.length === 0) return <p className="pt-1 pl-5.5 text-sm text-muted-foreground">No models</p>;
  return (
    <ul className="flex flex-col pt-1 pl-5.5">
      {models.map((m) => (
        <li key={m.id} className="flex items-baseline gap-3 py-1 text-sm">
          <span className="shrink-0">{m.label}</span>
          <span className="min-w-0 flex-1 truncate text-muted-foreground">{m.note}</span>
          {m.contextWindow !== null && (
            <span className="shrink-0 text-xs text-muted-foreground tabular-nums" title={`${m.contextWindow.toLocaleString()} token context`}>
              {formatTokens(m.contextWindow)}
            </span>
          )}
        </li>
      ))}
    </ul>
  );
}
