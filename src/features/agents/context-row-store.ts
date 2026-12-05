// Whether the project-context row is hidden from the threads sidebar, per project.
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { ProjectId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";

interface ContextRowStore {
  hidden: Record<ProjectId, true>;
  setHidden: (projectId: ProjectId, hidden: boolean) => void;
}

export const useContextRow = create<ContextRowStore>()(
  persist(
    (set) => ({
      hidden: {},
      setHidden: (projectId, hidden) =>
        set((s) => {
          const next = { ...s.hidden };
          if (hidden) next[projectId] = true;
          else delete next[projectId];
          return { hidden: next };
        }),
    }),
    { name: "muon.contextRow", storage: createJSONStorage(() => localStorage) },
  ),
);

/** The project's latest context agent (a build or an update), Done or not: the one the pinned row shows. */
export function latestContextAgent(agents: Record<string, AgentState>, projectId: ProjectId | null): AgentState | undefined {
  let latest: AgentState | undefined;
  for (const agent of Object.values(agents)) {
    if (agent.info.kind !== "context" || agent.info.projectId !== projectId) continue;
    if (!latest || agent.info.createdAt > latest.info.createdAt) latest = agent;
  }
  return latest;
}
