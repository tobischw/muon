import { toast } from "sonner";
import { api } from "@/lib/api";
import type { FileAccess, ProjectId } from "@/lib/protocol";
import { reloadExternalAgents } from "./store";

/** Save an agent's file access and "Always allow" globs in a project, then refresh the lists. */
export async function saveFilePolicy(projectId: ProjectId, agentId: string, [access, allow]: [FileAccess | null, string[]]) {
  try {
    await api.setExternalFileAccess(projectId, agentId, access, allow);
    reloadExternalAgents();
  } catch (err) {
    toast.error("Couldn't change file access", { description: String(err) });
  }
}
