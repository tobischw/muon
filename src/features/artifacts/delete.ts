// Deleting an artifact: the request the confirm dialog shows, and the deletion itself.
import { toast } from "sonner";
import { create } from "zustand";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import { mountedDocks } from "@/features/workspace/dock-registry";
import { isPanelParams } from "@/features/workspace/panels";
import { artifactLabel } from "./kind";

interface DeleteRequest {
  agentId: AgentId;
  path: string;
}

export const useArtifactDeleteRequest = create<{ request: DeleteRequest | null }>(() => ({ request: null }));

/** Asks before deleting: artifacts aren't in git, so there's no getting one back. */
export function requestDeleteArtifact(agentId: AgentId, path: string): void {
  useArtifactDeleteRequest.setState({ request: { agentId, path } });
}

export function dismissDeleteArtifact(): void {
  useArtifactDeleteRequest.setState({ request: null });
}

/** Deletes the file and closes its open tabs. Cards in the transcript then show it as deleted. */
export async function deleteArtifact(agentId: AgentId, path: string): Promise<boolean> {
  try {
    await api.deleteArtifact(agentId, path);
  } catch (err) {
    toast.error(`Couldn't delete ${artifactLabel(path)}`, { description: String(err) });
    return false;
  }
  for (const dock of mountedDocks().values()) {
    dock.panels
      .filter((panel) => isPanelParams(panel.params) && panel.params.kind === "artifact" && panel.params.path === path)
      .forEach((panel) => panel.api.close());
  }
  return true;
}
