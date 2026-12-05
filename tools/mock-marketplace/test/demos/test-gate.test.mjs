import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";

import { assertManifestFilesExist, assertSettingsDeclared, extensionDir, gitInit, hookInput, runHook, tempProject, writeFiles } from "./helpers.mjs";
import { AttemptCounter, detectTestCommand } from "../../extensions/muon-samples.test-gate@1.0.0/hooks/gate.mjs";

const SCRIPT = path.join(extensionDir("test-gate"), "hooks/gate.mjs");
const FAILING = 'node -e "console.log(\'1 failing: add() returns 3\'); process.exit(1)"';
const PASSING = 'node -e "console.log(\'all passing\')"';

function packageJson(testScript) {
  return JSON.stringify({ name: "demo", scripts: { test: testScript } });
}

/** A git repo whose tests fail, with an uncommitted change. */
function failingProject(t) {
  const cwd = tempProject(t, { "package.json": packageJson(FAILING), "src/math.js": "export const add = (a, b) => a + b;\n" });
  gitInit(cwd);
  fs.writeFileSync(path.join(cwd, "src/math.js"), "export const add = (a, b) => a - b;\n");
  return cwd;
}

/** A unique thread id whose attempt counter is removed after the test. */
function sessionFor(t, name) {
  const id = `gate-${name}-${process.pid}-${Date.now()}`;
  t.after(() => new AttemptCounter(id).reset());
  return id;
}

function stop(cwd, sessionId, args = []) {
  return runHook(SCRIPT, hookInput(cwd, "Stop", { session_id: sessionId, stop_hook_active: false, last_reply: "Done." }), { args });
}

test("manifest names real files and declared settings", () => {
  assertManifestFilesExist(assert, "test-gate");
  assertSettingsDeclared(assert, "test-gate", "testGate");
});

test("detects the test command from project files", (t) => {
  const detect = (files) => detectTestCommand(tempProject(t, files));
  assert.equal(detect({ "package.json": packageJson("vitest run"), "pnpm-lock.yaml": "" }), "pnpm test");
  assert.equal(detect({ "package.json": packageJson("jest"), "yarn.lock": "" }), "yarn test");
  assert.equal(detect({ "package.json": packageJson("jest") }), "npm test");
  assert.equal(detect({ "package.json": packageJson('echo "Error: no test specified" && exit 1') }), null);
  assert.equal(detect({ "Cargo.toml": "[package]\n" }), "cargo test");
  assert.equal(detect({ "pyproject.toml": "[tool.pytest.ini_options]\n", "uv.lock": "" }), "uv run pytest");
  assert.equal(detect({ "pytest.ini": "" }), "pytest");
  assert.equal(detect({ "go.mod": "module x\n" }), "go test ./...");
  assert.equal(detect({ "README.md": "" }), null);
});

test("failing tests keep the agent working, up to the attempt cap", (t) => {
  const cwd = failingProject(t);
  const session = sessionFor(t, "cap");
  const args = ["--max-attempts", "2"];

  const first = stop(cwd, session, args);
  assert.equal(first.code, 2);
  assert.match(first.stderr, /Tests failed \(`npm test`, attempt 1 of 2\)/);
  assert.match(first.stderr, /1 failing: add\(\) returns 3/);

  const second = stop(cwd, session, args);
  assert.equal(second.code, 2);
  assert.match(second.stderr, /attempt 2 of 2/);

  const third = stop(cwd, session, args);
  assert.equal(third.code, 0, "after the cap the agent may stop");
  assert.match(third.stderr, /still fails after 2 attempts/);

  const fresh = stop(cwd, session, args);
  assert.equal(fresh.code, 2, "the counter starts over after the cap");
  assert.match(fresh.stderr, /attempt 1 of 2/);

  writeFiles(cwd, { "package.json": packageJson(PASSING) });
  const passing = stop(cwd, session, args);
  assert.equal(passing.code, 0);
  assert.equal(passing.stderr, "");
});

test("passing tests reset the attempt count", (t) => {
  const cwd = failingProject(t);
  const session = sessionFor(t, "reset");
  assert.equal(stop(cwd, session).code, 2);
  writeFiles(cwd, { "package.json": packageJson(PASSING) });
  assert.equal(stop(cwd, session).code, 0);
  writeFiles(cwd, { "package.json": packageJson(FAILING) });
  assert.match(stop(cwd, session).stderr, /attempt 1 of 3/);
});

test("a clean worktree skips the tests unless onlyWhenChanged is off", (t) => {
  const cwd = tempProject(t, { "package.json": packageJson(FAILING) });
  gitInit(cwd);
  const session = sessionFor(t, "clean");
  assert.equal(stop(cwd, session).code, 0);
  assert.equal(stop(cwd, session, ["--only-when-changed", "false"]).code, 2);
});

test("the command setting overrides detection; unsubstituted settings use defaults", (t) => {
  const cwd = failingProject(t);
  const session = sessionFor(t, "override");
  assert.equal(stop(cwd, session, ["--command", PASSING]).code, 0);
  const unsubstituted = ["--command", "${setting:testGate.command}", "--max-attempts", "${setting:testGate.maxAttempts}", "--only-when-changed", "${setting:testGate.onlyWhenChanged}", "--timeout-seconds", "${setting:testGate.timeoutSeconds}"];
  const run = stop(cwd, session, unsubstituted);
  assert.equal(run.code, 2);
  assert.match(run.stderr, /`npm test`, attempt 1 of 3/);
});

test("a slow test run times out as a failure", (t) => {
  const cwd = failingProject(t);
  const run = stop(cwd, sessionFor(t, "timeout"), ["--command", 'node -e "setTimeout(() => {}, 5000)"', "--timeout-seconds", "1"]);
  assert.equal(run.code, 2);
  assert.match(run.stderr, /timed out after 1 s/);
});

test("no test command or broken input never blocks", (t) => {
  const cwd = tempProject(t, { "notes.txt": "" });
  assert.equal(stop(cwd, sessionFor(t, "none")).code, 0);
  assert.equal(runHook(SCRIPT, "not an object", { cwd }).code, 0);
});
