// The file each composer's next message is about, kept while its panel is hidden.
// Keyed like attachments: a thread's id, or `newThreadKey(projectId)`.
import { create } from "zustand";

interface FocusDraftsStore {
  files: Record<string, string>;
  /** Null clears it. */
  set: (composerKey: string, path: string | null) => void;
}

export const useFocusDrafts = create<FocusDraftsStore>((set) => ({
  files: {},
  set: (composerKey, path) =>
    set((s) => {
      const { [composerKey]: _old, ...rest } = s.files;
      return { files: path === null ? rest : { ...rest, [composerKey]: path } };
    }),
}));
