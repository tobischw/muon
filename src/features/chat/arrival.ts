import type { AgentKind } from "@/lib/protocol";
import type { TranscriptItem } from "@/store/agents";

/**
 * How a new transcript item enters:
 * - `send`: a message you just sent rises from the composer.
 * - `settle`: a message you queued while the agent worked; it already flew in as a pending
 *   message, so on delivery it only fades into its solid look.
 * - `arrive`: everything the agent adds, and a subagent's task, which comes from its parent.
 */
export type Arrival = "send" | "settle" | "arrive";

export function arrivalOf(item: TranscriptItem, agentKind: AgentKind, queuedTexts: ReadonlySet<string>): Arrival {
  if (item.kind !== "user" || agentKind === "subagent") return "arrive";
  return queuedTexts.has(item.text) ? "settle" : "send";
}
