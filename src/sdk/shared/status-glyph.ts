// The status glyph's look for a status, shared by <muon-status> and muon.css's .m-status
// classes. Labels and agent tints come from the app's own status module.
import { glyphTint, STATUS_LABEL } from "@/features/agents/status";
import type { AgentStatus } from "@/lib/protocol";

export const AGENT_STATUSES = Object.keys(STATUS_LABEL) as AgentStatus[];

export interface Glyph {
  status: AgentStatus;
  className: string;
  label: string;
  /** The agent's color for neutral states, or null to keep the status color. */
  color: string | null;
  /** Thinking and working share a shape, so switching between them doesn't restart the pulse. */
  shape: string;
}

export function parseStatus(value: string | null): AgentStatus {
  return AGENT_STATUSES.find((status) => status === value) ?? "idle";
}

export function parseAgentColor(value: string | null): number | undefined {
  if (value === null || value.trim() === "") return undefined;
  const n = Number(value);
  return Number.isInteger(n) ? n : undefined;
}

export function glyphFor(status: AgentStatus, agentColor?: number): Glyph {
  return {
    status,
    className: `m-status m-status-${status}`,
    label: STATUS_LABEL[status],
    color: glyphTint(status, agentColor),
    shape: status === "thinking" ? "working" : status,
  };
}
