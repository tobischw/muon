// The order of the activity bar's icons, as the user dragged them. One order for every project,
// remembered.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import { reorder } from "./views";

interface ActivityOrderStore {
  /** View keys; empty until the user first reorders. */
  order: string[];
  /** Moves `moved` to `target`'s place among `shown`, the keys as the bar shows them now. */
  move: (shown: readonly string[], moved: string, target: string) => void;
}

export const useActivityOrder = create<ActivityOrderStore>()(
  persist((set) => ({ order: [], move: (shown, moved, target) => set({ order: reorder(shown, moved, target) }) }), {
    name: "muon.activityBar",
    storage: createJSONStorage(() => localStorage),
  }),
);
