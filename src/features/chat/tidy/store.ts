// Which folded runs of steps the user has opened. Per session: folds start closed again.
import { create } from "zustand";
import type { AgentId } from "@/lib/protocol";

interface TidyStore {
  /** `openKey`s of every open group. */
  open: ReadonlySet<string>;
  setOpen: (agentId: AgentId, groupKey: string, open: boolean) => void;
}

/** Group keys are unique within an agent's transcript only. */
export function openKey(agentId: AgentId, groupKey: string): string {
  return `${agentId} ${groupKey}`;
}

export const useTidy = create<TidyStore>()((set) => ({
  open: new Set(),
  setOpen: (agentId, groupKey, open) =>
    set((s) => {
      const key = openKey(agentId, groupKey);
      if (s.open.has(key) === open) return s;
      const next = new Set(s.open);
      if (open) next.add(key);
      else next.delete(key);
      return { open: next };
    }),
}));

export function useGroupOpen(agentId: AgentId, groupKey: string): boolean {
  return useTidy((s) => s.open.has(openKey(agentId, groupKey)));
}
