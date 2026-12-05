// Reading and editing task lists in the UI. Pure.
import type { Task, TaskId, TaskOp, TaskStatus } from "@/lib/protocol";
import type { TrackedTask } from "@/store/tasks";

/** The engine's tool for agents' task lists. */
export const TASKS_TOOL = "tasks";

export const TASK_STATUSES: readonly TaskStatus[] = ["pending", "in_progress", "done", "blocked", "cancelled"];

export const TASK_STATUS_LABEL: Record<TaskStatus, string> = {
  pending: "Pending",
  in_progress: "In progress",
  done: "Done",
  blocked: "Blocked",
  cancelled: "Cancelled",
};

export interface TaskProgress {
  done: number;
  /** Tasks still planned: cancelled ones don't count. */
  total: number;
}

export function taskProgress(tasks: readonly Task[]): TaskProgress {
  const planned = tasks.filter((t) => t.status !== "cancelled");
  return { done: planned.filter((t) => t.status === "done").length, total: planned.length };
}

/** "3/7", or null without tasks. */
export function formatProgress(tasks: readonly Task[]): string | null {
  if (tasks.length === 0) return null;
  const { done, total } = taskProgress(tasks);
  return `${done}/${total}`;
}

/** The task that says where the plan stands: the one in progress, else a blocked one, else the next pending one. */
export function headlineTask<T extends Task>(tasks: readonly T[]): T | null {
  for (const status of ["in_progress", "blocked", "pending"] as const) {
    const task = tasks.find((t) => t.status === status);
    if (task) return task;
  }
  return null;
}

/**
 * Done tasks by the transcript item where they were finished (their latest change), titles joined:
 * the moments the timeline marks.
 */
export function completedAt(tasks: readonly TrackedTask[]): Map<string, string> {
  const done = new Map<string, string>();
  for (const task of tasks) {
    if (task.status !== "done" || task.changeKey === null) continue;
    const earlier = done.get(task.changeKey);
    done.set(task.changeKey, earlier ? `${earlier} · ${task.title}` : task.title);
  }
  return done;
}

/** Clicking a task's glyph steps it along: pending → in progress → done → pending. Blocked and cancelled reopen. */
export function nextStatus(status: TaskStatus): TaskStatus {
  switch (status) {
    case "pending":
      return "in_progress";
    case "in_progress":
      return "done";
    default:
      return "pending";
  }
}

/** Where a dragged task lands: before `target`, or after it. */
export type DropEdge = "before" | "after";

/** The move that drops `dragged` at `edge` of `target`, or null when it would stay where it is. */
export function moveOp(ids: readonly TaskId[], dragged: TaskId, target: TaskId, edge: DropEdge): TaskOp | null {
  const at = ids.indexOf(target);
  if (at === -1 || !ids.includes(dragged) || dragged === target) return null;
  const before = edge === "before" ? target : ids[at + 1];
  if (before === dragged) return null;
  const remaining = ids.filter((id) => id !== dragged);
  const landing = before === undefined ? remaining.length : remaining.indexOf(before);
  if (landing === ids.indexOf(dragged)) return null;
  return before === undefined ? { op: "move", id: dragged } : { op: "move", id: dragged, before };
}

/** Composer text for asking the agent about a task. */
export function askAboutText(task: Task): string {
  return `About task ${task.id} "${task.title}": `;
}

/** The message that asks the agent to take a task next. */
export function workOnNextText(task: Task): string {
  return `Work on task ${task.id} "${task.title}" next.`;
}
