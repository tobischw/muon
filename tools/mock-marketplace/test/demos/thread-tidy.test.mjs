import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";

import { computePermissions, loadExtension } from "../../lib/manifest.mjs";
import { extensionDir } from "./helpers.mjs";

const dir = extensionDir("thread-tidy");
const tidy = await import(pathToFileURL(path.join(dir, "tidy.js")).href);

const DAY = 24 * 60 * 60 * 1000;
const agent = (id, fields = {}) => ({ id, kind: "thread", status: "idle", startedAt: 0, archived: false, title: `Thread ${id}`, ...fields });

test("the manifest is valid and asks for what it uses", () => {
  const loaded = loadExtension(dir);
  assert.deepEqual(loaded.problems, []);
  assert.deepEqual(computePermissions(loaded.manifest, () => Buffer.from("")), ["agents:read", "menus", "settings", "threadMarks", "threads:organize"]);
});

test("idle threads: not working, not in Done, quiet since they started or last worked", () => {
  const now = 10 * DAY;
  const agents = [
    agent("old"),
    agent("busy", { status: "working" }),
    agent("done", { archived: true }),
    agent("sub", { kind: "subagent" }),
    agent("new", { startedAt: 9 * DAY }),
    agent("touched"),
    agent("older-fork", { kind: "fork", startedAt: -DAY }),
  ];
  const idle = tidy.idleThreads(agents, { touched: 9 * DAY }, now, 3);
  assert.deepEqual(
    idle.map((a) => a.id),
    ["older-fork", "old"],
  );
});

test("a thread seen working is active from then", () => {
  const before = {};
  assert.equal(tidy.noteActivity(before, { type: "status", agent: agent("a", { status: "idle" }) }, 5), before);
  assert.equal(tidy.noteActivity(before, { type: "tasks", agentId: "a" }, 5), before);
  assert.deepEqual(tidy.noteActivity(before, { type: "status", agent: agent("a", { status: "working" }) }, 5), { a: 5 });
});

test("folders from the setting, nested ones by path, and the top level", () => {
  assert.deepEqual(tidy.folderItems(["Bugs", " ", "Work/Reviews"]), [
    { label: "Bugs", value: "Bugs" },
    { label: "Work/Reviews", value: "Work/Reviews" },
    { label: "Top level", description: "Out of any folder", value: "" },
  ]);
  assert.deepEqual(tidy.folderPath("Work / Reviews"), ["Work", "Reviews"]);
  assert.equal(tidy.folderPath(""), null);
});

test("ticket numbers go in front of the name, once", () => {
  assert.equal(tidy.withTicket("lin-42", "Fix the login redirect"), "LIN-42 · Fix the login redirect");
  assert.equal(tidy.withTicket("LIN-43", "LIN-42 · Fix the login redirect"), "LIN-43 · Fix the login redirect");
  assert.equal(tidy.isTicket("LIN-42"), true);
  assert.equal(tidy.isTicket("not a ticket"), false);
});
