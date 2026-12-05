// The app's status colors (src/features/agents/status.ts), restated for the shot: the site
// can't import app modules that depend on the app's protocol types.
import type { AgentStatus, TaskStatus } from "./timeline";

export const STATUS_TEXT: Record<AgentStatus, string> = {
  working: "text-status-working",
  waiting: "text-status-waiting",
  done: "text-status-done",
};

/** Neutral statuses carry the agent's own color, so one glyph shows both. */
export function glyphTint(status: AgentStatus, color: number): string | undefined {
  return status === "done" ? agentColor(color) : undefined;
}

function agentColor(index: number): string {
  return `var(--agent-${index % 6})`;
}

export const TASK_TITLE_TONE: Record<TaskStatus, string> = {
  pending: "text-foreground/90",
  in_progress: "font-medium text-foreground",
  done: "text-muted-foreground line-through decoration-muted-foreground/50",
};

export const TASK_GLYPH_TONE: Record<TaskStatus, string> = {
  pending: "text-muted-foreground",
  in_progress: "text-status-working",
  done: "text-muted-foreground",
};
