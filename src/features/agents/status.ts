import type { AgentStatus } from "@/lib/protocol";

export const STATUS_LABEL: Record<AgentStatus, string> = {
  thinking: "Thinking",
  working: "Working",
  waiting: "Needs you",
  idle: "Ready",
  done: "Done",
  failed: "Failed",
  cancelled: "Stopped",
  interrupted: "Interrupted",
};

/** Tailwind text color for each status. Neutral states stay uncolored. */
export const STATUS_TEXT: Record<AgentStatus, string> = {
  thinking: "text-status-working",
  working: "text-status-working",
  waiting: "text-status-waiting",
  idle: "text-status-idle",
  done: "text-status-done",
  failed: "text-status-failed",
  cancelled: "text-status-idle",
  interrupted: "text-status-idle",
};

export function agentColor(index: number): string {
  return `var(--agent-${((index % 8) + 8) % 8})`;
}

/** Statuses that need no attention; their glyph can carry the agent's own color instead. */
const NEUTRAL_STATUSES: ReadonlySet<AgentStatus> = new Set(["idle", "done", "cancelled", "interrupted"]);

/** True while the agent is actively thinking or running a tool (not waiting on the user). */
export function isRunning(status: AgentStatus): boolean {
  return status === "thinking" || status === "working";
}

/** The agent's color for a neutral status glyph, or null to keep the status color. */
export function glyphTint(status: AgentStatus, color: number | undefined): string | null {
  return color !== undefined && NEUTRAL_STATUSES.has(status) ? agentColor(color) : null;
}
