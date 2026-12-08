// Per thread, the finished turn whose next steps the user cleared by picking one. Remembered, so a
// restart doesn't offer them again.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { AgentId } from "@/lib/protocol";

interface NextStepsStore {
  cleared: Record<AgentId, number>;
  clear: (agentId: AgentId, turn: number) => void;
}

export const useNextSteps = create<NextStepsStore>()(
  persist(
    (set) => ({
      cleared: {},
      clear: (agentId, turn) => set((s) => ({ cleared: { ...s.cleared, [agentId]: turn } })),
    }),
    { name: "muon.next-steps", storage: createJSONStorage(() => localStorage) },
  ),
);
