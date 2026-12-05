import type { ReactNode } from "react";
import type { AgentId } from "@/lib/protocol";
import { useFileIndex, WorktreeFilesContext } from "./worktree";

/** Looks up the agent's worktree files once, for every linked path in `children`. */
export function WorktreeFiles({ agentId, children }: { agentId: AgentId; children: ReactNode }) {
  return <WorktreeFilesContext value={useFileIndex(agentId)}>{children}</WorktreeFilesContext>;
}
