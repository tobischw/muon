// The plain label for a compaction in the transcript and on the sideline. Pure.
import { formatTokens } from "@/lib/format";
import type { CompactionReason } from "@/lib/protocol";

export interface Compaction {
  summary: string | null;
  reason?: CompactionReason;
  clearedOutputs?: number;
  savedTokens?: number;
}

const REASON_LABEL: Record<CompactionReason, string> = {
  threshold: "Compacted at the limit",
  turnStart: "Compacted before this turn",
  idle: "Compacted while idle",
  phaseDone: "Compacted after finishing tasks",
};

/** "Compacted while idle · saved ~38k tokens", "Cleared 14 old tool outputs"; older events: "Context compacted". */
export function compactionLabel({ summary, reason, clearedOutputs = 0, savedTokens }: Compaction): string {
  const what =
    summary === null && clearedOutputs > 0
      ? `Cleared ${clearedOutputs} old tool ${clearedOutputs === 1 ? "output" : "outputs"}`
      : reason
        ? REASON_LABEL[reason]
        : "Context compacted";
  return savedTokens && savedTokens > 0 ? `${what} · saved ~${formatTokens(savedTokens)} tokens` : what;
}
