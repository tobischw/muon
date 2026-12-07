// When a finished thread that sat unmerged gets a reminder: once per state of its branch. Pure: the
// caller passes the clock.
import type { AgentId, ProjectId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { isFinished, isUnmerged, unmergedLine, type WhenFinished } from "./merge-state";

const HOUR_MS = 3_600_000;

export interface ReminderInput {
  threads: readonly AgentState[];
  /** Per thread, the branch commit it was last reminded about. */
  reminded: Readonly<Record<AgentId, string>>;
  now: number;
  /** `threads.mergeReminderHours`; 0 turns reminders off. */
  hours: number;
  whenFinished: WhenFinished;
  canMergeIn: (projectId: ProjectId) => boolean;
}

/** Finished threads unmerged for at least `hours` since they stopped, not yet reminded about this commit, oldest first. */
export function dueReminders({ threads, reminded, now, hours, whenFinished, canMergeIn }: ReminderInput): AgentState[] {
  if (hours <= 0 || whenFinished === "never") return [];
  return threads
    .filter((t) => isFinished(t) && isUnmerged(t) && !t.merge?.uncommitted)
    .filter((t) => reminded[t.info.id] !== t.merge?.head && canMergeIn(t.info.projectId))
    .filter((t) => now - stoppedAt(t) >= hours * HOUR_MS)
    .sort((a, b) => stoppedAt(a) - stoppedAt(b));
}

function stoppedAt(thread: AgentState): number {
  return thread.endedAt ?? thread.startedAt;
}

/** The reminder's words: one thread by name, or how many. */
export function reminderText(due: readonly AgentState[]): { title: string; description: string } {
  if (due.length === 1) {
    const [thread] = due;
    return { title: `“${thread.info.title}” isn't merged`, description: unmergedLine(thread.merge!) };
  }
  return { title: `${due.length} finished threads aren't merged`, description: "Their work isn't on your branch yet." };
}
