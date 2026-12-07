// What this window remembers about merge prompts: "Not yet" answers, reminders sent and "Merge first?"
// answers (each per thread, until its branch changes), and the thread "Merge first?" is asking about.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { AgentId } from "@/lib/protocol";

interface MergeStore {
  /** Per thread, the `promptKey` the user answered "Not yet" for. */
  notYet: Record<AgentId, string>;
  /** Per thread, the branch commit a reminder went out for. */
  reminded: Record<AgentId, string>;
  /** Per thread, the branch commit "Merge first?" was answered for. */
  askedBeforeDone: Record<AgentId, string>;
  /** The thread "Merge first?" is asking about now. */
  mergeFirst: AgentId | null;
}

export const useMergeStore = create<MergeStore>()(
  persist((): MergeStore => ({ notYet: {}, reminded: {}, askedBeforeDone: {}, mergeFirst: null }), {
    name: "muon.merging",
    storage: createJSONStorage(() => localStorage),
    partialize: ({ mergeFirst: _asking, ...remembered }) => remembered,
  }),
);

type Remembered = "notYet" | "reminded" | "askedBeforeDone";

export function remember(what: Remembered, agentId: AgentId, value: string): void {
  useMergeStore.setState((s) => ({ [what]: { ...s[what], [agentId]: value } }));
}
