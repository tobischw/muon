import { useState, type KeyboardEvent } from "react";
import { Plus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cleanList } from "../model";
import type { ControlProps } from "./types";

/** An editable list: edit items in place, remove them, add new ones. Saved trimmed and de-duplicated. */
export function StringListControl({ labelId, describedBy, value, onChange }: ControlProps<string[]>) {
  const save = (items: string[]) => onChange(cleanList(items));
  const replace = (index: number, item: string) => save(value.map((current, i) => (i === index ? item : current)));
  const remove = (index: number) => save(value.filter((_, i) => i !== index));

  return (
    <div role="group" aria-labelledby={labelId} aria-describedby={describedBy} className="flex flex-col gap-1.5">
      {value.map((item, index) => (
        <ListItem key={`${index}:${item}`} item={item} onCommit={(next) => replace(index, next)} onRemove={() => remove(index)} />
      ))}
      <AddItem onAdd={(item) => save([...value, item])} />
    </div>
  );
}

function ListItem({ item, onCommit, onRemove }: { item: string; onCommit: (item: string) => void; onRemove: () => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft !== null && draft !== item) onCommit(draft);
    setDraft(null);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter") commit();
    if (e.key === "Escape") setDraft(null);
  };

  return (
    <div className="group/item flex items-center gap-1.5">
      <Input
        aria-label="Item"
        value={draft ?? item}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={onKeyDown}
        spellCheck={false}
        data-consumes-escape={draft !== null ? "" : undefined}
        className="h-8 font-mono text-[13px]"
      />
      <Button variant="ghost" size="icon-sm" aria-label={`Remove ${item}`} onClick={onRemove} className="text-muted-foreground">
        <X />
      </Button>
    </div>
  );
}

function AddItem({ onAdd }: { onAdd: (item: string) => void }) {
  const [text, setText] = useState("");
  const add = () => {
    if (!text.trim()) return;
    onAdd(text);
    setText("");
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter") add();
    if (e.key === "Escape") setText("");
  };

  return (
    <div className="flex items-center gap-1.5">
      <Input
        aria-label="New item"
        placeholder="Add item"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={onKeyDown}
        spellCheck={false}
        data-consumes-escape={text ? "" : undefined}
        className="h-8 font-mono text-[13px]"
      />
      <Button variant="ghost" size="icon-sm" aria-label="Add item" onClick={add} disabled={!text.trim()} className="text-muted-foreground">
        <Plus />
      </Button>
    </div>
  );
}
