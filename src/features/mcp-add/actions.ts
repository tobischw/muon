// Adding MCP servers and answering agents' proposals, with a toast when it fails.
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { McpServerAdd, ProjectId } from "@/lib/protocol";

/** Adds one server; throws so a dialog can stay open. */
export async function addServer(projectId: ProjectId, add: McpServerAdd): Promise<void> {
  try {
    await api.addMcpServer(projectId, add);
  } catch (err) {
    toast.error(`Couldn’t add ${add.name}`, { description: String(err) });
    throw err;
  }
}

/** Adds each in turn; returns the names that failed (each with its own toast). */
export async function addServers(projectId: ProjectId, adds: McpServerAdd[]): Promise<string[]> {
  const failed: string[] = [];
  for (const add of adds) {
    await addServer(projectId, add).catch(() => failed.push(add.name));
  }
  return failed;
}

/** Adds the proposed server (maybe edited), or cancels with null; throws so the dialog stays open. */
export async function resolveServerProposal(proposalId: string, add: McpServerAdd | null): Promise<void> {
  try {
    await api.resolveMcpServerProposal(proposalId, add);
  } catch (err) {
    toast.error(add ? `Couldn’t add ${add.name}` : "Couldn’t cancel it", { description: String(err) });
    throw err;
  }
}
