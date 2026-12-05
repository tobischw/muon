// Whether the sideline rail is shown next to transcripts; remembered across launches.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

interface SidelineStore {
  shown: boolean;
  setShown: (shown: boolean) => void;
}

export const useSideline = create<SidelineStore>()(
  persist((set) => ({ shown: true, setShown: (shown) => set({ shown }) }), {
    name: "muon.sideline",
    storage: createJSONStorage(() => localStorage),
  }),
);
