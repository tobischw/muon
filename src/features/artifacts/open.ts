import type { AgentId } from "@/lib/protocol";
import { openPanel } from "@/features/workspace/open";

/**
 * Opens an artifact in its own dock tab, like a file: `keep: false` opens it in the reusable
 * preview tab (a single click in a list), `beside` in a group to the side.
 */
export function openArtifact(agentId: AgentId, path: string, { keep = true, beside = false }: { keep?: boolean; beside?: boolean } = {}): void {
  openPanel({ kind: "artifact", agentId, path }, { keep, beside });
}
