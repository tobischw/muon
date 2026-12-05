// Whether the task list above the composer is open. One choice for every agent, remembered.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

interface TaskDockStore {
  open: boolean;
  setOpen: (open: boolean) => void;
}

export const useTaskDock = create<TaskDockStore>()(
  persist((set) => ({ open: false, setOpen: (open) => set({ open }) }), {
    name: "muon.taskDock",
    storage: createJSONStorage(() => localStorage),
  }),
);
