// The board's logic: every thread's task list (and its subagents') as cards in status columns,
// optionally in one swimlane per thread, and a drag into the task-list edits that make it happen.
// Pure, so it's tested with node:test (tools/mock-marketplace/test/demos/ticket-board.test.mjs).

/** Columns left to right. Cancelled is shown only when asked for. */
export const COLUMNS = [
  { status: "pending", title: "To do" },
  { status: "in_progress", title: "In progress" },
  { status: "blocked", title: "Blocked" },
  { status: "done", title: "Done" },
  { status: "cancelled", title: "Cancelled" },
];

export function visibleColumns(showCancelled) {
  return showCancelled ? COLUMNS : COLUMNS.filter((c) => c.status !== "cancelled");
}

/** The thread an agent belongs to: its topmost ancestor. */
export function threadOf(agentId, byId) {
  let agent = byId.get(agentId);
  while (agent?.parentId && byId.has(agent.parentId)) agent = byId.get(agent.parentId);
  return agent ?? null;
}

/**
 * The task lists on the board: each thread's own, then its subagents', newest thread first.
 * Threads in Done (and their subagents) only with `includeDone`; context agents never; empty lists never.
 * `tasks` maps agent ids to their task lists.
 */
export function boardLists(agents, tasks, { includeDone = false } = {}) {
  const byId = new Map(agents.map((a) => [a.id, a]));
  const lists = [];
  for (const agent of agents) {
    if (agent.kind === "context") continue;
    const thread = threadOf(agent.id, byId);
    if (!thread || thread.kind === "context" || (thread.archived && !includeDone)) continue;
    const items = tasks.get(agent.id) ?? [];
    if (items.length === 0) continue;
    lists.push({
      agentId: agent.id,
      threadId: thread.id,
      threadTitle: thread.title,
      color: thread.color,
      subagent: agent.id === thread.id ? null : agent.title,
      startedAt: agent.startedAt,
      threadStartedAt: thread.startedAt,
      tasks: items,
    });
  }
  return lists.sort(
    (a, b) =>
      b.threadStartedAt - a.threadStartedAt ||
      a.threadId.localeCompare(b.threadId) ||
      (a.subagent === null ? -1 : 0) - (b.subagent === null ? -1 : 0) ||
      a.startedAt - b.startedAt,
  );
}

/** The threads that have lists, in board order, for the filter chips. */
export function boardThreads(lists) {
  const threads = new Map();
  for (const list of lists) {
    if (!threads.has(list.threadId)) threads.set(list.threadId, { id: list.threadId, title: list.threadTitle, color: list.color });
  }
  return [...threads.values()];
}

/**
 * The thread ids a selection shows, or null for all. A selection is "all", "this" (the thread the
 * board was opened from, if any) or a list of picked thread ids.
 */
export function selectedThreads(selection, thisThreadId) {
  if (selection === "this") return thisThreadId ? new Set([thisThreadId]) : null;
  if (Array.isArray(selection) && selection.length > 0) return new Set(selection);
  return null;
}

/**
 * Lists after the filters: only the `threads` (a set, or null for all), and only tasks whose text
 * contains `text`. A list whose thread or subagent name matches keeps all its tasks.
 */
export function filterLists(lists, { threads = null, text = "" } = {}) {
  const needle = text.trim().toLowerCase();
  const has = (value) => typeof value === "string" && value.toLowerCase().includes(needle);
  return lists.flatMap((list) => {
    if (threads && !threads.has(list.threadId)) return [];
    if (!needle || has(list.threadTitle) || has(list.subagent)) return [list];
    const tasks = list.tasks.filter((t) => has(t.title) || has(t.detail) || has(t.note));
    return tasks.length > 0 ? [{ ...list, tasks }] : [];
  });
}

/** A card: one task on one list. */
function card(list, task) {
  return {
    key: `${list.agentId}:${task.id}`,
    agentId: list.agentId,
    threadId: list.threadId,
    threadTitle: list.threadTitle,
    color: list.color,
    subagent: list.subagent,
    task,
  };
}

/** Each column's cards: list by list, in list order. */
export function cardsByStatus(lists) {
  const columns = Object.fromEntries(COLUMNS.map((c) => [c.status, []]));
  for (const list of lists) {
    for (const task of list.tasks) columns[task.status]?.push(card(list, task));
  }
  return columns;
}

/** One swimlane per thread, its subagents' lists included, each with its own columns. */
export function threadLanes(lists) {
  return boardThreads(lists).map((thread) => {
    const own = lists.filter((l) => l.threadId === thread.id);
    return { ...thread, count: own.reduce((n, l) => n + l.tasks.length, 0), columns: cardsByStatus(own) };
  });
}

/**
 * Where a dragged card may land. `target` is `{ status, lane?, before? }`: the column, the thread
 * of the swimlane (when grouped by thread) and the card it would go before (null for the end).
 * A card stays on its own list: never into another thread's lane, and never between another
 * list's cards in its own column. Onto another list's card in a different column only changes its status.
 */
export function canDrop(drag, target) {
  if (target.lane && target.lane !== drag.threadId) return false;
  const foreign = target.before && target.before.agentId !== drag.agentId;
  return !(foreign && target.status === drag.task.status);
}

/** The `{ agentId, ops }` a drop makes, or null when it's refused. `lists` are unfiltered. */
export function planDrop(lists, drag, target) {
  if (!canDrop(drag, target)) return null;
  const list = lists.find((l) => l.agentId === drag.agentId);
  if (!list) return null;
  const before = target.before && target.before.agentId === drag.agentId ? target.before.task.id : null;
  return { agentId: drag.agentId, ops: dropOps(list.tasks, drag.task.id, target.status, before) };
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
  if (task.status !== status) ops.push({ op: "update", id: taskId, status });

  const others = tasks.filter((t) => t.id !== taskId);
  let before = beforeId;
  if (before === null) {
    const lastInColumn = others.findLastIndex((t) => t.status === status);
    // An empty column: keep the task where it is in the list.
    if (lastInColumn === -1) return ops;
    before = others[lastInColumn + 1]?.id ?? null;
  }
  const index = tasks.findIndex((t) => t.id === taskId);
  const nextNow = tasks[index + 1]?.id ?? null;
  if (before !== nextNow) ops.push(before === null ? { op: "move", id: taskId } : { op: "move", id: taskId, before });
  return ops;
}
