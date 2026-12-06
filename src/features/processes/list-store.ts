// Which processes panels have their Finished group open, remembered per panel. Closed is the
// default, so only open ones are stored.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

interface ProcessListStore {
  finishedOpen: Record<string, true>;
  setFinishedOpen: (listId: string, open: boolean) => void;
}

export const useProcessList = create<ProcessListStore>()(
  persist(
    (set) => ({
      finishedOpen: {},
      setFinishedOpen: (listId, open) =>
        set((s) => {
          const finishedOpen = { ...s.finishedOpen };
          if (open) finishedOpen[listId] = true;
          else delete finishedOpen[listId];
          return { finishedOpen };
        }),
    }),
    { name: "muon.processList", storage: createJSONStorage(() => localStorage) },
  ),
);
