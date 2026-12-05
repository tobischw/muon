import { isArtifactPath, type AgentId } from "@/lib/protocol";
import { useUi } from "@/store/ui";
import { openArtifact } from "@/features/artifacts/open";
import type { FileRef } from "./file-refs";

/** Opens an artifact in its preview, or a worktree file in a file panel. */
export function openFileRef(agentId: AgentId | null, { path, line }: FileRef) {
  if (isArtifactPath(path)) {
    if (agentId) openArtifact(agentId, path);
    return;
  }
  useUi.getState().openFile(path, { target: line ? { line } : undefined });
}
