import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";

import { extensionDir, hookInput, runHook, tempProject } from "./helpers.mjs";

const PLUGIN = extensionDir("claude-code-plugin");
const SCRIPT = path.join(PLUGIN, "hooks/no-verify.mjs");
const readJson = (rel) => JSON.parse(fs.readFileSync(path.join(PLUGIN, rel), "utf8"));

function bash(cwd, command, toolName = "Bash") {
  return runHook(SCRIPT, hookInput(cwd, "PreToolUse", { tool_name: toolName, tool_input: { command } }));
}

test("is a Claude Code plugin folder, not a Muon extension", () => {
  assert.ok(!fs.existsSync(path.join(PLUGIN, "muon-extension.json")));
  const plugin = readJson(".claude-plugin/plugin.json");
  assert.equal(plugin.name, "commit-hygiene");
  assert.match(plugin.version, /^\d+\.\d+\.\d+$/);
  assert.ok(fs.existsSync(path.join(PLUGIN, "skills/changelog-entry/SKILL.md")));
  for (const command of ["commit.md", "explain.md"]) {
    assert.match(fs.readFileSync(path.join(PLUGIN, "commands", command), "utf8"), /^---\ndescription: .+\n/);
  }
  assert.deepEqual(Object.keys(readJson(".mcp.json").mcpServers), ["time"]);
});

test("hooks.json uses Claude Code's shape and points at the script", () => {
  const { hooks } = readJson("hooks/hooks.json");
  const [group] = hooks.PreToolUse;
  assert.equal(group.matcher, "Bash");
  assert.equal(group.hooks[0].type, "command");
  assert.match(group.hooks[0].command, /\$\{CLAUDE_PLUGIN_ROOT\}\/hooks\/no-verify\.mjs/);
});

test("blocks commits and pushes that skip git hooks", (t) => {
  const cwd = tempProject(t);
  for (const command of ["git commit --no-verify -m wip", "git commit -nm wip", "git add -A && git commit -n -m x", "git push --no-verify"]) {
    const run = bash(cwd, command);
    assert.equal(run.code, 2, command);
    assert.match(run.stderr, /skips the repository's git hooks/);
  }
  assert.equal(bash(cwd, "git commit --no-verify -m x", "bash").code, 2, "Muon's tool name works too");
});

test("allows everything else", (t) => {
  const cwd = tempProject(t);
  for (const command of ["git commit -m 'no-verify was removed'", "git commit -m x", "git log -n 3", "ls -n"]) {
    assert.equal(bash(cwd, command).code, 0, command);
  }
  assert.equal(runHook(SCRIPT, hookInput(cwd, "PreToolUse", { tool_name: "Read", tool_input: { file_path: "x" } })).code, 0);
});
