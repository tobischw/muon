import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentContact, ProjectId } from "@/lib/protocol";
import { reloadExternalAgents } from "./store";

/** Save whether agents may ask an external agent on their own in a project, then refresh the lists. */
export async function saveContactPolicy(projectId: ProjectId, agentId: string, contact: AgentContact | null) {
  try {
    await api.setExternalAgentContact(projectId, agentId, contact);
    reloadExternalAgents();
  } catch (err) {
    toast.error("Couldn't change the setting", { description: String(err) });
  }
}
