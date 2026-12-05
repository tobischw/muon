import { useState, type KeyboardEvent } from "react";
import { Input } from "@/components/ui/input";
import { parseNumber, type NumericKind } from "../model";
import type { ControlProps } from "./types";

/** Edits a draft; commits on Enter or blur when it parses and is in range. Escape reverts. */
export function NumberControl({ id, describedBy, value, onChange, kind }: ControlProps<number> & { kind: NumericKind }) {
  const [draft, setDraft] = useState<string | null>(null);
  const parsed = draft === null ? null : parseNumber(draft, kind);
  const error = parsed && !parsed.ok ? parsed.error : null;
  const errorId = `${id}-error`;

  const commit = () => {
    if (!parsed?.ok) return;
    if (parsed.value !== value) onChange(parsed.value);
    setDraft(null);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter") commit();
    if (e.key === "Escape") setDraft(null);
  };

  return (
    <div className="flex flex-col items-end gap-1">
      <Input
        id={id}
        type="number"
        inputMode={kind.type === "integer" ? "numeric" : "decimal"}
        step={kind.type === "integer" ? 1 : "any"}
        min={kind.min ?? undefined}
        max={kind.max ?? undefined}
        value={draft ?? String(value)}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={onKeyDown}
        aria-invalid={error ? true : undefined}
        aria-describedby={[describedBy, error && errorId].filter(Boolean).join(" ") || undefined}
        data-consumes-escape={draft !== null ? "" : undefined}
        className="w-28 text-right tabular-nums"
      />
      {error && (
        <p id={errorId} className="text-xs text-destructive">
          {error}
        </p>
      )}
    </div>
  );
}
