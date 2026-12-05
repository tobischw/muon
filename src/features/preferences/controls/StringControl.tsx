import { useState, type KeyboardEvent } from "react";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import type { ControlProps } from "./types";

/** Edits a draft; commits on blur, Enter (single line) or ⌘Enter (multiline). Escape reverts. */
export function StringControl({ id, describedBy, value, onChange, multiline }: ControlProps<string> & { multiline: boolean }) {
  const [draft, setDraft] = useState<string | null>(null);

  const commit = () => {
    if (draft !== null && draft !== value) onChange(draft);
    setDraft(null);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter" && (!multiline || e.metaKey || e.ctrlKey)) commit();
    if (e.key === "Escape") setDraft(null);
  };
  const shared = {
    id,
    value: draft ?? value,
    onBlur: commit,
    onKeyDown,
    spellCheck: false,
    "aria-describedby": describedBy,
    "data-consumes-escape": draft !== null ? "" : undefined,
  };

  return multiline ? (
    <Textarea {...shared} onChange={(e) => setDraft(e.target.value)} className="max-h-80 min-h-24 font-mono text-[13px]" />
  ) : (
    <Input {...shared} onChange={(e) => setDraft(e.target.value)} className="w-64" />
  );
}
