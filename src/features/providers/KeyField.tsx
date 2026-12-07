import { useRef, useState } from "react";
import { X } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { ProviderSummary } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useProviders } from "./store";

const PLACEHOLDER: Record<ProviderSummary["keyStatus"], string> = {
  saved: "Paste a new key to replace it",
  env: "Paste a key to use instead",
  command: "Paste a key (the command is used instead)",
  missing: "Paste API key",
  notNeeded: "Optional key",
};

interface KeyFieldProps {
  provider: ProviderSummary;
  autoFocus?: boolean;
  onSaved?: () => void;
  className?: string;
}

/** A provider's key: saves on Enter or blur, Escape discards. Stored by the engine, never in settings.json. */
export function KeyField({ provider, autoFocus, onSaved, className }: KeyFieldProps) {
  const setKey = useProviders((s) => s.setKey);
  const [draft, setDraft] = useState("");
  // Enter saves, then the blur that may follow must not save again.
  const saving = useRef(false);

  const save = async () => {
    const key = draft.trim();
    if (!key || saving.current) return;
    saving.current = true;
    if (await setKey(provider.id, key)) {
      setDraft("");
      toast.success(`${provider.name} key saved`);
      onSaved?.();
    }
    saving.current = false;
  };

  return (
    <div className={cn("flex items-center gap-1", className)}>
      <Input
        type="password"
        autoComplete="off"
        spellCheck={false}
        autoFocus={autoFocus}
        aria-label={`${provider.name} API key`}
        placeholder={PLACEHOLDER[provider.keyStatus]}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => void save()}
        onKeyDown={(e) => {
          if (e.key === "Enter") void save();
          if (e.key === "Escape") setDraft("");
        }}
        data-consumes-escape={draft ? "" : undefined}
        className="h-8 font-mono"
      />
      {provider.keyStatus === "saved" && (
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={`Clear ${provider.name} key`}
          title="Clear key"
          onClick={() => void setKey(provider.id, "")}
          className="shrink-0 text-muted-foreground"
        >
          <X />
        </Button>
      )}
    </div>
  );
}
