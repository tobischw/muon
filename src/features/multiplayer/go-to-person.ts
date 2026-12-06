// Clicking someone in the presence stack goes where they are, the way a shared doc jumps to
// another person's cursor: their thread, and the diff or file they have open in it.
import type { PresencePlace, ProjectId } from "@/lib/protocol";
import { openAgent, openPanel, openView } from "@/features/workspace/open";
import { useTabs } from "@/features/workspace/tabs-store";
import { useAgents } from "@/store/agents-store";
import { placeTarget } from "./presence-stack";

/** Opens what they're looking at in `projectId`; without a thread to go to, the Multiplayer panel. */
export function goToPerson(projectId: ProjectId, view: PresencePlace | null): void {
  const { thread, panel } = placeTarget(view);
  useTabs.getState().openProject(projectId);
  if (!thread || !useAgents.getState().agents[thread]) {
    openView({ kind: "people" });
    return;
  }
  openAgent(thread);
  if (panel) openPanel(panel);
}
