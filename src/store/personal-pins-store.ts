// The pins this Mac keeps for threads on someone else's computer (see personal-pins.ts), in local
// storage. The agents store lays them over every update.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { AgentId } from "@/lib/protocol";
import { withPin, type PersonalPins } from "./personal-pins";

interface PersonalPinsStore {
  pins: PersonalPins;
  setPinned: (threadId: AgentId, pinned: boolean) => void;
}

export const usePersonalPins = create<PersonalPinsStore>()(
  persist(
    (set) => ({
      pins: {},
      setPinned: (threadId, pinned) => set((s) => ({ pins: withPin(s.pins, threadId, pinned) })),
    }),
    { name: "muon.personalPins", storage: createJSONStorage(() => localStorage), partialize: (s) => ({ pins: s.pins }) },
  ),
);
