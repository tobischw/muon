// The layout offers the user applied or passed on ("Not now"), per project, remembered so an offer
// never comes back. UI state only: the engine just refuses an agent's repeat.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { ProjectId } from "@/lib/protocol";

interface HandledLayoutsStore {
  /** Offer keys (see `offerKey`) by project. */
  byProject: Record<ProjectId, string[]>;
  handle: (projectId: ProjectId, key: string) => void;
}

export const useHandledLayouts = create<HandledLayoutsStore>()(
  persist(
    (set) => ({
      byProject: {},
      handle: (projectId, key) =>
        set((s) => {
          const keys = s.byProject[projectId] ?? [];
          return keys.includes(key) ? s : { byProject: { ...s.byProject, [projectId]: [...keys, key] } };
        }),
    }),
    {
      name: "muon.layoutOffers",
      storage: createJSONStorage(() => localStorage),
    },
  ),
);

const NONE: readonly string[] = [];

/** The keys handled in `projectId`; a stable array, so selectors don't re-render needlessly. */
export function useHandledKeys(projectId: ProjectId | null): readonly string[] {
  return useHandledLayouts((s) => (projectId ? (s.byProject[projectId] ?? NONE) : NONE));
}
