// Whether the running processes above the composer are listed open. One choice for every thread,
// remembered, as the task dock does.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

interface ProcessDockStore {
  open: boolean;
  setOpen: (open: boolean) => void;
}

export const useProcessDock = create<ProcessDockStore>()(
  persist((set) => ({ open: false, setOpen: (open) => set({ open }) }), {
    name: "muon.processDock",
    storage: createJSONStorage(() => localStorage),
  }),
);
