import type { ProjectId } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { sharedComposer, type SharedComposer } from "./people";
import { useComputer, useMultiplayerEnabled, useRole } from "./use-people";

const UNCHANGED: SharedComposer = { placeholder: null, blocked: null };

/** What a thread's composer says and allows when the thread is on someone else's computer. */
export function useSharedComposer(projectId: ProjectId): SharedComposer {
  const enabled = useMultiplayerEnabled();
  const computer = useComputer(projectId);
  const role = useRole(projectId);
  const hasProvider = useWorkspace((s) => s.settings?.hasApiKey ?? true);
  const name = useWorkspace((s) => s.projects.find((p) => p.id === projectId)?.name ?? "this project");
  return enabled ? sharedComposer(computer, role, hasProvider, name) : UNCHANGED;
}
