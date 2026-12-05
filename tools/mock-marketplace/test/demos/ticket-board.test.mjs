import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";

import { bundledDir, readBundledManifest } from "./helpers.mjs";

// Built into Muon as muon.ticket-board.
const board = await import(pathToFileURL(path.join(bundledDir("ticket-board"), "board.js")).href);

const task = (id, status, title = `Task ${id}`) => ({ id, title, detail: null, status, note: null });
const tasks = [task(1, "done"), task(2, "in_progress"), task(3, "pending"), task(4, "pending"), task(5, "cancelled")];

const agent = (id, fields = {}) => ({
  id,
  parentId: null,
  projectId: "p",
  title: `Agent ${id}`,
  kind: "thread",
  status: "idle",
  startedAt: 0,
  color: 0,
  archived: false,
  ...fields,
});

// Two threads (b newer), b with a subagent, a third in Done, and a context agent.
const agents = [
  agent("a", { title: "Fix login", startedAt: 1, color: 1 }),
  agent("b", { title: "Dark mode", startedAt: 2, color: 2 }),
  agent("b-sub", { parentId: "b", kind: "subagent", title: "Explorer", startedAt: 3, color: 5 }),
  agent("old", { title: "Old work", startedAt: 0, archived: true }),
  agent("ctx", { kind: "context" }),
];
const lists = (includeDone = false) =>
  board.boardLists(
    agents,
    new Map([
      ["a", [task(1, "pending", "Write the test"), task(2, "in_progress")]],
      ["b", [task(1, "pending"), task(2, "done"), task(3, "cancelled")]],
      ["b-sub", [task(1, "blocked", "Read the theme code")]],
      ["old", [task(1, "done")]],
      ["ctx", [task(1, "pending")]],
    ]),
    { includeDone },
  );
const keys = (cards) => cards.map((c) => c.key);

test("lists every active thread's tasks, newest first, its subagents after it in its color", () => {
  const all = lists();
  assert.deepEqual(
    all.map((l) => [l.agentId, l.threadId, l.subagent, l.color]),
    [
      ["b", "b", null, 2],
      ["b-sub", "b", "Explorer", 2],
      ["a", "a", null, 1],
    ],
  );
  assert.deepEqual(
    lists(true).map((l) => l.agentId),
    ["b", "b-sub", "a", "old"],
    "Done threads behind the toggle",
  );
  assert.deepEqual(board.boardThreads(all), [
    { id: "b", title: "Dark mode", color: 2 },
    { id: "a", title: "Fix login", color: 1 },
  ]);
});

test("groups by status: one column per status, cards carrying their thread", () => {
  const columns = board.cardsByStatus(lists());
  assert.deepEqual(keys(columns.pending), ["b:1", "a:1"]);
  assert.deepEqual(keys(columns.in_progress), ["a:2"]);
  assert.deepEqual(keys(columns.blocked), ["b-sub:1"]);
  assert.deepEqual(keys(columns.done), ["b:2"]);
  assert.deepEqual(keys(columns.cancelled), ["b:3"]);
  assert.deepEqual(
    [columns.blocked[0].threadTitle, columns.blocked[0].subagent],
    ["Dark mode", "Explorer"],
  );
  assert.deepEqual(
    board.visibleColumns(false).map((c) => c.title),
    ["To do", "In progress", "Blocked", "Done"],
  );
  assert.equal(board.visibleColumns(true).at(-1).title, "Cancelled");
});

test("groups by thread: a lane per thread with its subagents' cards", () => {
  const lanes = board.threadLanes(lists());
  assert.deepEqual(
    lanes.map((l) => [l.id, l.count]),
    [
      ["b", 4],
      ["a", 2],
    ],
  );
  assert.deepEqual(keys(lanes[0].columns.blocked), ["b-sub:1"]);
  assert.deepEqual(keys(lanes[1].columns.pending), ["a:1"]);
});

test("filters by thread selection and text", () => {
  const all = lists();
  assert.equal(board.selectedThreads("all", "a"), null);
  assert.deepEqual([...board.selectedThreads("this", "a")], ["a"]);
  assert.equal(board.selectedThreads("this", null), null, "no thread to be in");
  assert.deepEqual([...board.selectedThreads(["a", "b"], null)], ["a", "b"]);
  assert.equal(board.selectedThreads([], null), null);

  const onlyB = board.filterLists(all, { threads: new Set(["b"]) });
  assert.deepEqual(
    onlyB.map((l) => l.agentId),
    ["b", "b-sub"],
  );
  const text = board.filterLists(all, { text: "TEST" });
  assert.deepEqual(
    text.map((l) => [l.agentId, l.tasks.map((t) => t.id)]),
    [["a", [1]]],
  );
  const byName = board.filterLists(all, { text: "explorer" });
  assert.deepEqual(
    byName.map((l) => l.agentId),
    ["b-sub"],
    "a subagent's name matches its whole list",
  );
});

test("refuses drops across threads and lists", () => {
  const columns = board.cardsByStatus(lists());
  const [bTodo, aTodo] = columns.pending;
  const subBlocked = columns.blocked[0];
  // Another thread's lane.
  assert.equal(board.canDrop(aTodo, { status: "pending", lane: "b", before: null }), false);
  // Its own lane, even a subagent's card in its thread's lane.
  assert.equal(board.canDrop(subBlocked, { status: "done", lane: "b", before: null }), true);
  // Between another list's cards in its own column: that would be a reorder across lists.
  assert.equal(board.canDrop(aTodo, { status: "pending", before: bTodo }), false);
  assert.equal(board.planDrop(lists(), aTodo, { status: "pending", before: bTodo }), null);
  // Onto another list's card in another column: only the status changes.
  assert.deepEqual(board.planDrop(lists(), subBlocked, { status: "pending", before: aTodo }), {
    agentId: "b-sub",
    ops: [{ op: "update", id: 1, status: "pending" }],
  });
});

test("plans a drop as edits to the card's own list", () => {
  const all = lists();
  const columns = board.cardsByStatus(all);
  const aTodo = columns.pending[1];
  const aDoing = columns.in_progress[0];
  // Before its own list's card in another column.
  assert.deepEqual(board.planDrop(all, aTodo, { status: "in_progress", before: aDoing }), {
    agentId: "a",
    ops: [{ op: "update", id: 1, status: "in_progress" }],
  });
  // To the end of Done, in its lane.
  assert.deepEqual(board.planDrop(all, aDoing, { status: "done", lane: "a", before: null }), {
    agentId: "a",
    ops: [{ op: "update", id: 2, status: "done" }],
  });
});

test("a drop to another column changes the status, and the place if needed", () => {
  // Onto the end of In progress: right after task 2, which is where 3 already is.
  assert.deepEqual(board.dropOps(tasks, 3, "in_progress", null), [{ op: "update", id: 3, status: "in_progress" }]);
  // Before task 2 in In progress.
  assert.deepEqual(board.dropOps(tasks, 4, "in_progress", 2), [
    { op: "update", id: 4, status: "in_progress" },
    { op: "move", id: 4, before: 2 },
  ]);
  // Into an empty column: only the status.
  assert.deepEqual(board.dropOps(tasks, 3, "blocked", null), [{ op: "update", id: 3, status: "blocked" }]);
});

test("a drop in the same column reorders, or does nothing", () => {
  assert.deepEqual(board.dropOps(tasks, 4, "pending", 3), [{ op: "move", id: 4, before: 3 }]);
  assert.deepEqual(board.dropOps(tasks, 3, "pending", 4), [], "already right before 4");
  assert.deepEqual(board.dropOps(tasks, 4, "pending", null), [], "already last in To do");
  assert.deepEqual(board.dropOps(tasks, 3, "pending", 3), [], "onto itself");
  // To the end of Done: after task 1, the only other done task, so before task 2.
  assert.deepEqual(board.dropOps(tasks, 5, "done", null), [
    { op: "update", id: 5, status: "done" },
    { op: "move", id: 5, before: 2 },
  ]);
  assert.deepEqual(board.dropOps(tasks, 1, "done", null), [], "already the only done task");
});

test("manifest: a Board panel, a task-list button and a background page that can read and edit task lists", () => {
  const m = readBundledManifest("ticket-board");
  assert.deepEqual(m.permissions, ["agents:read", "agents:control"]);
  const [panel] = m.contributes.panels;
  assert.deepEqual([panel.title, panel.icon, panel.scope], ["Board", "lucide:square-kanban", "thread"]);
  const [action] = m.contributes.taskListActions;
  const command = m.contributes.commands.find((c) => c.id === action.command);
  assert.equal(command.panel, panel.id, "the task-list button opens the board");
  assert.equal(m.main, "main.html");
  assert.equal(m.activation, "startup", "so the Open board command is registered at launch");
});
