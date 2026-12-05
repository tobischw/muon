import type { AgentId } from "@/lib/protocol";
import { openPanel } from "@/features/workspace/open";

/** The one way to open an artifact's full preview: a dock panel in the active tab. */
export function openArtifact(agentId: AgentId, path: string): void {
  openPanel({ kind: "artifact", agentId, path }, { keep: true });
}
