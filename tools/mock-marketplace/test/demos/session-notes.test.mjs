import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";

import { assertManifestFilesExist, assertSettingsDeclared, extensionDir, gitInit, hookInput, readManifest, runHook, tempProject, writeFiles } from "./helpers.mjs";
import { AUTO_END, AUTO_START, notePath } from "../../extensions/muon-samples.session-notes@1.0.0/hooks/notes.mjs";

const SCRIPT = path.join(extensionDir("session-notes"), "hooks/notes.mjs");
const THREAD = "3f9c2a7e-1111-2222-3333-444455556666";

function stop(cwd, lastReply) {
  return runHook(SCRIPT, hookInput(cwd, "Stop", { session_id: THREAD, stop_hook_active: false, last_reply: lastReply }));
}

function sessionStart(cwd, args = []) {
  return runHook(SCRIPT, hookInput(cwd, "SessionStart", { source: "startup" }), { args });
}

test("manifest names real files, declared settings and the prompt command", () => {
  assertManifestFilesExist(assert, "session-notes");
  assertSettingsDeclared(assert, "session-notes", "sessionNotes");
  const command = readManifest("session-notes").contributes.commands.find((c) => c.id === "writeNotes");
  assert.match(command.prompt, /\.muon\/notes/);
});

test("Stop writes a note with the summary and what changed", (t) => {
  const cwd = tempProject(t, { "src/utils/a.js": "1\n" });
  gitInit(cwd);
  fs.renameSync(path.join(cwd, "src/utils"), path.join(cwd, "src/lib"));

  const run = stop(cwd, "Renamed utils to lib and updated the imports.");
  assert.equal(run.code, 0, run.stderr);
  assert.equal(run.stdout, "");

  const file = notePath(cwd, THREAD);
  assert.match(path.basename(file), /^\d{4}-\d{2}-\d{2}-3f9c2a7e\.md$/);
  const note = fs.readFileSync(file, "utf8");
  assert.match(note, /# Session notes, thread 3f9c2a7e/);
  assert.match(note, /## Summary\n\nRenamed utils to lib and updated the imports\./);
  assert.match(note, /## Files changed/);
  assert.match(note, /src\/utils\/a\.js/);
  assert.match(note, /## Diff stat/);
});

test("a later Stop rewrites only the auto block", (t) => {
  const cwd = tempProject(t);
  stop(cwd, "First turn.");
  const file = notePath(cwd, THREAD);
  const withAgentNotes = fs.readFileSync(file, "utf8").replace(AUTO_START, `## Decisions\n\nKept the old API.\n\n${AUTO_START}`);
  fs.writeFileSync(file, withAgentNotes);

  stop(cwd, "Second turn.");
  const note = fs.readFileSync(file, "utf8");
  assert.match(note, /Kept the old API\./);
  assert.match(note, /Second turn\./);
  assert.doesNotMatch(note, /First turn\./);
  assert.equal(note.split(AUTO_START).length, 2, "one auto block");
  assert.equal(note.split(AUTO_END).length, 2);
});

test("outside git the note still has the summary", (t) => {
  const cwd = tempProject(t);
  assert.equal(stop(cwd, "Answered a question.").code, 0);
  const note = fs.readFileSync(notePath(cwd, THREAD), "utf8");
  assert.match(note, /Answered a question\./);
  assert.doesNotMatch(note, /## Files changed/);
});

test("SessionStart injects the newest notes as additionalContext", (t) => {
  const cwd = tempProject(t);
  writeFiles(cwd, {
    ".muon/notes/2026-12-01-aaaaaaaa.md": "# Oldest\n\nSet up the project.\n",
    ".muon/notes/2026-12-02-bbbbbbbb.md": "# Middle\n\nAdded login.\n",
    ".muon/notes/2026-12-03-cccccccc.md": "# Newest\n\nFixed the logout bug.\n",
  });
  const times = [1, 2, 3].map((d) => new Date(2026, 11, d));
  ["aaaaaaaa", "bbbbbbbb", "cccccccc"].forEach((id, i) => fs.utimesSync(path.join(cwd, `.muon/notes/2026-12-0${i + 1}-${id}.md`), times[i], times[i]));

  const run = sessionStart(cwd, ["--inject", "2"]);
  assert.equal(run.code, 0, run.stderr);
  const context = run.json.additionalContext;
  assert.match(context, /Fixed the logout bug/);
  assert.match(context, /Added login/);
  assert.doesNotMatch(context, /Set up the project/);
  assert.ok(context.indexOf("Newest") < context.indexOf("Middle"), "newest first");
});

test("a note written by Stop reaches the next thread", (t) => {
  const cwd = tempProject(t);
  stop(cwd, "Switched the cache to Redis.");
  const run = sessionStart(cwd, ["--inject", "${setting:sessionNotes.inject}"]);
  assert.match(run.json.additionalContext, /Switched the cache to Redis\./);
});

test("no notes, or inject 0, adds nothing", (t) => {
  const cwd = tempProject(t);
  assert.equal(sessionStart(cwd).stdout, "");
  stop(cwd, "Something.");
  assert.equal(sessionStart(cwd, ["--inject", "0"]).stdout, "");
});

test("long notes are truncated", (t) => {
  const cwd = tempProject(t, { ".muon/notes/big.md": "x".repeat(50_000) });
  const context = sessionStart(cwd).json.additionalContext;
  assert.ok(context.length < 7000, `context is ${context.length} chars`);
});
