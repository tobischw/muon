import { useId } from "react";
import { Check } from "lucide-react";
import { isUsable } from "@/features/providers";
import type { ProviderSummary } from "@/lib/protocol";

interface ProviderChoiceProps {
  providers: ProviderSummary[];
  value: string;
  onChange: (id: string) => void;
}

/** Providers as a row of selectable chips; ones that already have a key show a check. */
export function ProviderChoice({ providers, value, onChange }: ProviderChoiceProps) {
  const name = useId();
  return (
    <fieldset className="flex flex-wrap gap-2">
      <legend className="sr-only">Provider</legend>
      {providers.map((p) => (
        <label
          key={p.id}
          className="flex h-10 cursor-pointer items-center gap-2 rounded-lg border px-4 transition-colors hover:bg-accent/50 has-checked:border-foreground has-focus-visible:ring-[3px] has-focus-visible:ring-ring/50"
        >
          <input type="radio" name={name} value={p.id} checked={value === p.id} onChange={() => onChange(p.id)} className="sr-only" />
          {p.name}
          {isUsable(p) && <Check aria-label="Ready" className="size-3.5 text-muted-foreground" />}
        </label>
      ))}
    </fieldset>
  );
}
