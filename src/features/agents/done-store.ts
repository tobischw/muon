// Remembered UI state around Done: whether the sidebar section is open, and "Not yet" answers.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { AgentId } from "@/lib/protocol";

/** How long "Moved … to Done" stays up: long enough to read it and reach Show or Undo. */
export const DONE_TOAST_MS = 12_000;

interface DoneStore {
  sectionOpen: boolean;
  setSectionOpen: (open: boolean) => void;
  /** Per thread, the finished turn the user answered "Not yet" for. */
  notYet: Record<AgentId, number>;
  dismiss: (agentId: AgentId, turn: number) => void;
}

export const useDone = create<DoneStore>()(
  persist(
    (set) => ({
      sectionOpen: false,
      setSectionOpen: (sectionOpen) => set({ sectionOpen }),
      notYet: {},
      dismiss: (agentId, turn) => set((s) => ({ notYet: { ...s.notYet, [agentId]: turn } })),
    }),
    { name: "muon.done", storage: createJSONStorage(() => localStorage) },
  ),
);
