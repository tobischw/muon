import type { ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { sharedComposer, type SharedComposer } from "./people";
import { useComputer, useMultiplayerEnabled, useRole } from "./use-people";

const UNCHANGED: SharedComposer = { placeholder: null, blocked: null };

/** What a thread's composer says and allows when the thread is on someone else's computer. */
export function useSharedComposer(projectId: ProjectId): SharedComposer {
  const enabled = useMultiplayerEnabled();
  const computer = useComputer(projectId);
  const role = useRole(projectId);
  // In `host` mode, as on a runner, the host's keys pay for every turn: yours aren't needed.
  const hostPays = useAgents((s) => s.shared[projectId]?.policy.turns === "host");
  const hasProvider = useWorkspace((s) => s.settings?.hasApiKey ?? true) || hostPays;
  const name = useWorkspace((s) => s.projects.find((p) => p.id === projectId)?.name ?? "this project");
  return enabled ? sharedComposer(computer, role, hasProvider, name) : UNCHANGED;
}
