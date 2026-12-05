import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";

import { assertManifestFilesExist, assertSettingsDeclared, extensionDir, hookInput, runHook, tempProject } from "./helpers.mjs";

const SCRIPT = path.join(extensionDir("format-on-edit"), "hooks/format.mjs");
const HAS_RUSTFMT = spawnSync("rustfmt", ["--version"]).status === 0;
/** A PATH without user tools, so a globally installed formatter can't change the outcome. */
const BARE_PATH = "/usr/bin:/bin";

function edited(cwd, file, { isError = false } = {}) {
  return hookInput(cwd, "PostToolUse", {
    tool_name: "edit_file",
    tool_input: { path: file, old_string: "a", new_string: "b" },
    tool_response: { is_error: isError, summary: `Edited ${file}`, output: "ok" },
  });
}

test("manifest names real files and declared settings", () => {
  assertManifestFilesExist(assert, "format-on-edit");
  assertSettingsDeclared(assert, "format-on-edit", "formatOnEdit");
});

test("rustfmt reformats an edited .rs file and tells the agent", { skip: !HAS_RUSTFMT && "rustfmt isn't installed" }, (t) => {
  const cwd = tempProject(t, {
    "Cargo.toml": '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2024"\n',
    "src/lib.rs": "pub fn  add( a:i32,b:i32)->i32{a+b}\n",
  });
  const run = runHook(SCRIPT, edited(cwd, "src/lib.rs"));
  assert.equal(run.code, 0, run.stderr);
  assert.match(run.json?.additionalContext ?? "", /rustfmt reformatted src\/lib\.rs/);
  assert.equal(fs.readFileSync(path.join(cwd, "src/lib.rs"), "utf8"), "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n");

  const again = runHook(SCRIPT, edited(cwd, "src/lib.rs"));
  assert.equal(again.code, 0);
  assert.equal(again.stdout, "", "an already formatted file says nothing");
});

test("a .rs file outside a Cargo project is left alone", (t) => {
  const cwd = tempProject(t, { "lib.rs": "fn  x(){}\n" });
  const run = runHook(SCRIPT, edited(cwd, "lib.rs"));
  assert.equal(run.code, 0);
  assert.equal(run.stdout, "");
  assert.equal(fs.readFileSync(path.join(cwd, "lib.rs"), "utf8"), "fn  x(){}\n");
});

test("a .ts file is skipped cleanly when the project doesn't use prettier", (t) => {
  const cwd = tempProject(t, { "package.json": '{"name":"x"}', "src/a.ts": "const  a=1\n" });
  const run = runHook(SCRIPT, edited(cwd, "src/a.ts"), { env: { PATH: BARE_PATH } });
  assert.equal(run.code, 0);
  assert.equal(run.stdout, "");
  assert.equal(run.stderr, "");
});

test("prettier configured but not installed is skipped cleanly", (t) => {
  const cwd = tempProject(t, { ".prettierrc": "{}", "src/a.ts": "const  a=1\n" });
  const run = runHook(SCRIPT, edited(cwd, "src/a.ts"), { env: { PATH: BARE_PATH } });
  assert.equal(run.code, 0);
  assert.equal(run.stdout, "");
  assert.equal(fs.readFileSync(path.join(cwd, "src/a.ts"), "utf8"), "const  a=1\n");
});

test("the project's own prettier runs on files the agent edits", (t) => {
  const cwd = tempProject(t, {
    "package.json": JSON.stringify({ name: "x", devDependencies: { prettier: "^3.0.0" } }),
    "src/a.ts": "const  a=1\n",
    // A stand-in for node_modules/.bin/prettier: records its arguments and rewrites the file.
    "node_modules/.bin/prettier": '#!/bin/sh\necho "$@" > "$(dirname "$0")/../../prettier-args.txt"\nprintf "const a = 1;\\n" > "$2"\n',
  });
  fs.chmodSync(path.join(cwd, "node_modules/.bin/prettier"), 0o755);
  const run = runHook(SCRIPT, edited(cwd, "src/a.ts"), { env: { PATH: BARE_PATH } });
  assert.equal(run.code, 0, run.stderr);
  assert.match(run.json?.additionalContext ?? "", /prettier reformatted src\/a\.ts/);
  assert.equal(fs.readFileSync(path.join(cwd, "src/a.ts"), "utf8"), "const a = 1;\n");
  assert.equal(fs.readFileSync(path.join(cwd, "prettier-args.txt"), "utf8").trim(), `--write ${path.join(cwd, "src/a.ts")}`);
});

test("a formatter that fails is reported on stderr, never as a block", (t) => {
  const cwd = tempProject(t, { ".prettierrc": "{}", "a.ts": "x", "node_modules/.bin/prettier": "#!/bin/sh\necho 'SyntaxError: nope' >&2\nexit 2\n" });
  fs.chmodSync(path.join(cwd, "node_modules/.bin/prettier"), 0o755);
  const run = runHook(SCRIPT, edited(cwd, "a.ts"), { env: { PATH: BARE_PATH } });
  assert.equal(run.code, 0);
  assert.equal(run.stdout, "");
  assert.match(run.stderr, /prettier failed on a\.ts: SyntaxError: nope/);
});

test("failed edits, missing files and the enabled setting are respected", (t) => {
  const cwd = tempProject(t, { "Cargo.toml": "[package]\n", "lib.rs": "fn  x(){}\n" });
  assert.equal(runHook(SCRIPT, edited(cwd, "lib.rs", { isError: true })).stdout, "");
  assert.equal(runHook(SCRIPT, edited(cwd, "gone.rs")).stdout, "");
  assert.equal(runHook(SCRIPT, edited(cwd, "lib.rs"), { args: ["--enabled", "false"] }).stdout, "");
  assert.equal(fs.readFileSync(path.join(cwd, "lib.rs"), "utf8"), "fn  x(){}\n");
});
