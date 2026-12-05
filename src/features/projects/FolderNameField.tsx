import { Folder } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";

interface FolderNameFieldProps {
  value: string;
  onChange: (value: string) => void;
  /** The name derived from the prompt, used when the field is left empty. */
  placeholder: string;
}

/** An optional folder name, tucked behind a small "Name…" link until asked for. */
export function FolderNameField({ value, onChange, placeholder }: FolderNameFieldProps) {
  const [open, setOpen] = useState(false);

  if (!open) {
    return (
      <Button variant="ghost" size="sm" onClick={() => setOpen(true)} className="text-muted-foreground">
        Name…
      </Button>
    );
  }
  return (
    <label className="flex h-8 items-center gap-1.5 rounded-md border px-2 text-sm text-muted-foreground focus-within:border-ring">
      <Folder className="size-3.5 shrink-0" />
      <input
        autoFocus
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onBlur={() => {
          if (!value.trim()) setOpen(false);
        }}
        placeholder={placeholder}
        aria-label="Folder name"
        spellCheck={false}
        className="w-40 bg-transparent text-foreground outline-none placeholder:text-muted-foreground/70"
      />
    </label>
  );
}
