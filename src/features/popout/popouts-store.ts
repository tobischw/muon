// The pop-out windows, saved so the ones open at quit reopen at launch. Only the main window
// writes it; a pop-out reads its own entry (see popouts.ts).
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import { api, type PopoutBounds } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import { popoutShowing, withBounds, withoutPopout, withPopout, type Popout } from "./popouts";
import { mainWindowStorage } from "./window-mode";

interface PopoutsStore {
  popouts: Popout[];
  add: (popout: Popout) => void;
  remove: (id: string) => void;
  setBounds: (id: string, bounds: PopoutBounds) => void;
}

export const usePopouts = create<PopoutsStore>()(
  persist(
    (set) => ({
      popouts: [],
      add: (popout) => set((s) => ({ popouts: withPopout(s.popouts, popout) })),
      remove: (id) => set((s) => ({ popouts: withoutPopout(s.popouts, id) })),
      setBounds: (id, bounds) => set((s) => ({ popouts: withBounds(s.popouts, id, bounds) })),
    }),
    { name: "muon.popouts", storage: createJSONStorage(() => mainWindowStorage()) },
  ),
);

/** A pop-out's saved entry, read when its window loads. */
export function findPopout(id: string): Popout | undefined {
  return usePopouts.getState().popouts.find((p) => p.id === id);
}

/**
 * Brings forward the pop-out window opened on an agent; false when there's none. One whose window
 * turns out to be gone is forgotten, and `otherwise` runs instead.
 */
export function focusPopoutShowing(agentId: AgentId, otherwise: () => void): boolean {
  const popout = popoutShowing(usePopouts.getState().popouts, agentId);
  if (!popout) return false;
  api.popoutFocus(popout.id).then(
    (open) => {
      if (open) return;
      usePopouts.getState().remove(popout.id);
      otherwise();
    },
    (err) => console.warn("couldn't bring a window forward", err),
  );
  return true;
}
