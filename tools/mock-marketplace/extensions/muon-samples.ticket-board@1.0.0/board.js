// Ticket board's logic: tasks into columns, and a drag into the task-list edits that make it
// happen. Pure, so it's tested with node:test (tools/mock-marketplace/test/demos/ticket-board.test.mjs).

/** Columns left to right. Cancelled tasks sit in Done, struck through. */
export const COLUMNS = [
  { status: "pending", title: "To do" },
  { status: "in_progress", title: "Doing" },
  { status: "blocked", title: "Blocked" },
  { status: "done", title: "Done" },
];

export function columnOf(task) {
  return task.status === "cancelled" ? "done" : task.status;
}

/** Each column's tasks, in list order. */
export function groupTasks(tasks) {
  const columns = Object.fromEntries(COLUMNS.map((c) => [c.status, []]));
  for (const task of tasks) columns[columnOf(task)]?.push(task);
  return columns;
}

/**
 * The edits that move `taskId` into column `status`, before the card `beforeId` (or at the end
 * of the column with null). The board is one ordered list seen by status, so "end of column"
 * means just before the next task after that column's last one. No edits when nothing changes.
 */
export function dropOps(tasks, taskId, status, beforeId) {
  const task = tasks.find((t) => t.id === taskId);
  if (!task || beforeId === taskId) return [];
  const ops = [];
  if (columnOf(task) !== status) ops.push({ op: "update", id: taskId, status });

  const others = tasks.filter((t) => t.id !== taskId);
  let before = beforeId;
  if (before === null) {
    const lastInColumn = others.findLastIndex((t) => columnOf(t) === status);
    before = lastInColumn === -1 ? null : (others[lastInColumn + 1]?.id ?? null);
    // An empty column: keep the task where it is in the list.
    if (lastInColumn === -1) return ops;
  }
  const index = tasks.findIndex((t) => t.id === taskId);
  const nextNow = tasks[index + 1]?.id ?? null;
  if (before !== nextNow) ops.push(before === null ? { op: "move", id: taskId } : { op: "move", id: taskId, before });
  return ops;
}
