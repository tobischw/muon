// Each composer's unsent text, kept while its panel is hidden.
// Keyed like attachments: a thread's id, or `newThreadKey(projectId)`.
import { create } from "zustand";

interface DraftsStore {
  drafts: Record<string, string>;
  /** Bumped when text is put back into a composer, so the composer takes focus. */
  restored: Record<string, number>;
  setDraft: (key: string, text: string) => void;
  /** Puts a withdrawn message back in the composer, ahead of anything typed since. */
  restore: (key: string, text: string) => void;
}

export const useDrafts = create<DraftsStore>((set) => ({
  drafts: {},
  restored: {},
  setDraft: (key, text) => set((s) => ({ drafts: { ...s.drafts, [key]: text } })),
  restore: (key, text) =>
    set((s) => ({
      drafts: { ...s.drafts, [key]: withRestored(s.drafts[key] ?? "", text) },
      restored: { ...s.restored, [key]: (s.restored[key] ?? 0) + 1 },
    })),
}));

export function withRestored(draft: string, text: string): string {
  return draft.trim() ? `${text}\n\n${draft}` : text;
}
