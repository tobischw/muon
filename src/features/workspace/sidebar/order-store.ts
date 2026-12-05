// The order of the activity bar's icons, as the user dragged them. One order for every project,
// remembered.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import { insertBefore, reorder } from "./views";

interface ActivityOrderStore {
  /** View keys; empty until the user first reorders. */
  order: string[];
  /** Moves `moved` to `target`'s place among `shown`, the keys as the bar shows them now. */
  move: (shown: readonly string[], moved: string, target: string) => void;
  /** Puts `key`, a panel just dropped on the bar, before `before` (or last) among `shown`. */
  place: (shown: readonly string[], key: string, before: string | null) => void;
}

export const useActivityOrder = create<ActivityOrderStore>()(
  persist(
    (set) => ({
      order: [],
      move: (shown, moved, target) => set({ order: reorder(shown, moved, target) }),
      place: (shown, key, before) => set({ order: insertBefore(shown, key, before) }),
    }),
    {
      name: "muon.activityBar",
      storage: createJSONStorage(() => localStorage),
    },
  ),
);
