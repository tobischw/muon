// "Not now" answers to the finished-threads offer, per project, kept across restarts.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { ProjectId } from "@/lib/protocol";
import type { CleanupSnooze } from "./cleanup";

interface CleanupStore {
  snoozed: Record<ProjectId, CleanupSnooze>;
  /** Hides the offer for the project while it has at most `count` finished threads (for a day). */
  snooze: (projectId: ProjectId, count: number, at: number) => void;
}

export const useCleanup = create<CleanupStore>()(
  persist(
    (set) => ({
      snoozed: {},
      snooze: (projectId, count, at) => set((s) => ({ snoozed: { ...s.snoozed, [projectId]: { count, at } } })),
    }),
    { name: "muon.cleanup", storage: createJSONStorage(() => localStorage) },
  ),
);
