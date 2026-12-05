import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";

import { extensionDir, readManifest } from "./helpers.mjs";

const board = await import(pathToFileURL(path.join(extensionDir("ticket-board"), "board.js")).href);

const task = (id, status) => ({ id, title: `Task ${id}`, detail: null, status, note: null });
const tasks = [task(1, "done"), task(2, "in_progress"), task(3, "pending"), task(4, "pending"), task(5, "cancelled")];

test("groups tasks into columns, cancelled under Done", () => {
  const columns = board.groupTasks(tasks);
  assert.deepEqual(columns.pending.map((t) => t.id), [3, 4]);
  assert.deepEqual(columns.in_progress.map((t) => t.id), [2]);
  assert.deepEqual(columns.blocked, []);
  assert.deepEqual(columns.done.map((t) => t.id), [1, 5]);
});

test("a drop to another column changes the status, and the place if needed", () => {
  // Onto the end of Doing: right after task 2, which is where 3 already is.
  assert.deepEqual(board.dropOps(tasks, 3, "in_progress", null), [{ op: "update", id: 3, status: "in_progress" }]);
  // Before task 2 in Doing.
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
  // To the end of Done: after task 5, the last task overall.
  assert.deepEqual(board.dropOps(tasks, 1, "done", null), [{ op: "move", id: 1 }]);
});

test("manifest: a thread panel that may read and edit task lists", () => {
  const m = readManifest("ticket-board");
  assert.deepEqual(m.permissions, ["agents:read", "agents:control"]);
  assert.equal(m.contributes.panels[0].scope, "thread");
});
