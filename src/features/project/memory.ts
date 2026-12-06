// Project memory in the UI: how a change reads in the chat, how Undo reverses it, and what an
// inline edit in the Project panel asks the engine to do.
import type { MemoryScope } from "@/lib/protocol";

/** One entry's change, as `memoryChanged` carries it. */
export interface MemoryChange {
  scope: MemoryScope;
  /** The entry now; absent when it was removed. */
  text?: string;
  /** What it replaced; absent when it's new. */
  previous?: string;
}

/** A change to ask the engine for. */
export type MemoryOp =
  | { op: "save"; scope: MemoryScope; text: string; replaces: string | null }
  | { op: "remove"; scope: MemoryScope; text: string };

/** The chat row's words: "Remembered", "Updated memory" or "Forgot", and the entry it's about. */
export function changeLine(change: MemoryChange): { label: string; entry: string } {
  const where = change.scope === "shared" ? " in MEMORY.md" : "";
  if (change.text !== undefined && change.previous !== undefined) return { label: `Updated memory${where}`, entry: change.text };
  if (change.text !== undefined) return { label: `Remembered${where}`, entry: change.text };
  return { label: `Forgot${where}`, entry: change.previous ?? "" };
}

/** What puts memory back as it was before `change`. */
export function undoOf(change: MemoryChange): MemoryOp | null {
  const { scope, text, previous } = change;
  if (text !== undefined && previous !== undefined) return { op: "save", scope, text: previous, replaces: text };
  if (text !== undefined) return { op: "remove", scope, text };
  if (previous !== undefined) return { op: "save", scope, text: previous, replaces: null };
  return null;
}

/** An entry being written in the Project panel: `original` is null for a new one. */
export interface MemoryDraft {
  scope: MemoryScope;
  original: string | null;
  text: string;
}

/** What committing `draft` does: emptying an entry removes it; an unchanged one does nothing. */
export function commitDraft(draft: MemoryDraft): MemoryOp | null {
  const text = draft.text.trim();
  const { scope, original } = draft;
  if (original === null) return text ? { op: "save", scope, text, replaces: null } : null;
  if (!text) return { op: "remove", scope, text: original };
  if (text === original) return null;
  return { op: "save", scope, text, replaces: original };
}
