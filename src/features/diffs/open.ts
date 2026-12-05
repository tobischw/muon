// Opening a Monaco diff tab for one change.
import type { AgentId } from "@/lib/protocol";
import { openPanel } from "@/features/workspace/open";
import type { DiffSource } from "./source";

/** A preview tab, reused for the next diff opened, unless kept. */
export function openDiff(agentId: AgentId, path: string, source?: DiffSource): void {
  openPanel({ kind: "diff", agentId, path, source });
}
