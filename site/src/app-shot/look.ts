// The app's status colors (src/features/agents/status.ts, src/features/tasks/TaskGlyph.tsx),
// restated for the shot: the site can't import app modules that depend on the app's protocol types.
import type { AgentStatus, TaskStatus } from "./timeline";

/** Always the status's own color, never an agent's: done is green for every agent. */
export const STATUS_TEXT: Record<AgentStatus, string> = {
  working: "text-status-working",
  waiting: "text-status-waiting",
  done: "text-status-done",
};

export const TASK_GLYPH_TONE: Record<TaskStatus, string> = {
  pending: "text-muted-foreground",
  in_progress: "text-status-working",
  done: "text-muted-foreground",
};

/** An activity bar badge: a count in a status color (src/features/workspace/sidebar/views.ts). */
export interface Badge {
  count: number;
  tone: "waiting" | "working" | "idle";
}

export const BADGE_TONE: Record<Badge["tone"], string> = {
  waiting: "bg-status-waiting",
  working: "bg-status-working",
  idle: "bg-status-idle",
};
