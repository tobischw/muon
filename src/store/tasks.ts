// Each agent's task list, remembering where in its transcript each task last changed. Pure.
import type { Task } from "@/lib/protocol";

/** A task, with the key of the transcript item nearest its latest change (to scroll to), if any. */
export interface TrackedTask extends Task {
  changeKey: string | null;
}

/**
 * The list a `tasksChanged` event carries. Tasks that are new or changed point at `anchor`, the
 * transcript's latest item (for the agent's own edits, its `tasks` call); the rest keep theirs.
 */
export function trackTasks(previous: readonly TrackedTask[], next: readonly Task[], anchor: string | null): TrackedTask[] {
  const before = new Map(previous.map((task) => [task.id, task]));
  return next.map((task) => {
    const old = before.get(task.id);
    return { ...task, changeKey: old && sameTask(old, task) ? old.changeKey : anchor };
  });
}

function sameTask(a: Task, b: Task): boolean {
  return a.title === b.title && a.status === b.status && a.detail === b.detail && a.note === b.note;
}
