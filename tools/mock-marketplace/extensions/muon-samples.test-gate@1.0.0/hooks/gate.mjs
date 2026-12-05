#!/usr/bin/env node
// Test gate: a Stop command hook. When an agent is about to end its turn,
// runs the project's tests. A failure exits 2 with the output's tail on
// stderr, which keeps the agent working with that as feedback, up to
// `maxAttempts` times in a row. Errors in the hook itself never block.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const BLOCK_EXIT_CODE = 2;
const OUTPUT_TAIL_BYTES = 4096;
const NPM_PLACEHOLDER_TEST = /no test specified/;

export const DEFAULTS = { command: "", maxAttempts: 3, onlyWhenChanged: true, timeoutSeconds: 300 };

/** The test command for the project in `cwd`, or `null` when there's none. */
export function detectTestCommand(cwd) {
  const has = (name) => fs.existsSync(path.join(cwd, name));
  const pkg = readJson(path.join(cwd, "package.json"));
  const testScript = pkg?.scripts?.test;
  if (typeof testScript === "string" && !NPM_PLACEHOLDER_TEST.test(testScript)) {
    if (has("pnpm-lock.yaml")) return "pnpm test";
    if (has("yarn.lock")) return "yarn test";
    if (has("bun.lock") || has("bun.lockb")) return "bun run test";
    return "npm test";
  }
  if (has("Cargo.toml")) return "cargo test";
  if (has("pytest.ini") || fileMentions(path.join(cwd, "pyproject.toml"), "pytest")) {
    return has("uv.lock") ? "uv run pytest" : "pytest";
  }
  if (has("go.mod")) return "go test ./...";
  return null;
}

/** Whether `git status` shows uncommitted changes. Outside git, assume there are. */
export function hasUncommittedChanges(cwd) {
  const status = spawnSync("git", ["status", "--porcelain"], { cwd, encoding: "utf8" });
  if (status.status !== 0) return true;
  return status.stdout.trim() !== "";
}

/** Consecutive blocks per thread, kept in the temp folder between hook runs. */
export class AttemptCounter {
  constructor(sessionId, dir = path.join(os.tmpdir(), "muon-test-gate")) {
    this.file = path.join(dir, `${String(sessionId).replace(/[^\w.-]/g, "_")}.json`);
  }

  get count() {
    return readJson(this.file)?.count ?? 0;
  }

  set count(value) {
    fs.mkdirSync(path.dirname(this.file), { recursive: true });
    fs.writeFileSync(this.file, JSON.stringify({ count: value }));
  }

  reset() {
    fs.rmSync(this.file, { force: true });
  }
}

/**
 * Decide whether the agent may stop.
 * @returns {{ block: boolean, reason?: string, note?: string }}
 */
export function gate(input, options = DEFAULTS) {
  const cwd = input.cwd ?? process.cwd();
  const command = options.command || detectTestCommand(cwd);
  if (!command) return { block: false };
  if (options.onlyWhenChanged && !hasUncommittedChanges(cwd)) return { block: false };

  const attempts = new AttemptCounter(input.session_id);
  const run = runTests(command, cwd, options.timeoutSeconds);
  if (run.passed) {
    attempts.reset();
    return { block: false };
  }
  if (attempts.count >= options.maxAttempts) {
    attempts.reset();
    return { block: false, note: `test-gate: \`${command}\` still fails after ${options.maxAttempts} attempts; letting the agent stop.` };
  }
  attempts.count += 1;
  return {
    block: true,
    reason: `Tests failed (\`${command}\`, attempt ${attempts.count} of ${options.maxAttempts}). Fix the failures before you finish.\n\n${run.tail}`,
  };
}

function runTests(command, cwd, timeoutSeconds) {
  const result = spawnSync("sh", ["-c", command], {
    cwd,
    encoding: "utf8",
    timeout: timeoutSeconds * 1000,
    maxBuffer: 64 * 1024 * 1024,
    env: { ...process.env, CI: "1" },
  });
  if (result.error?.code === "ETIMEDOUT") {
    return { passed: false, tail: `The tests timed out after ${timeoutSeconds} s.` };
  }
  const output = `${result.stdout ?? ""}${result.stderr ?? ""}`.trim();
  return { passed: result.status === 0, tail: tail(output || `exit code ${result.status}`) };
}

function tail(text) {
  if (Buffer.byteLength(text) <= OUTPUT_TAIL_BYTES) return text;
  return `…\n${Buffer.from(text).subarray(-OUTPUT_TAIL_BYTES).toString("utf8")}`;
}

function readJson(file) {
  try {
    return JSON.parse(fs.readFileSync(file, "utf8"));
  } catch {
    return null;
  }
}

function fileMentions(file, word) {
  try {
    return fs.readFileSync(file, "utf8").includes(word);
  } catch {
    return false;
  }
}

// ---- Settings arrive as command-line arguments --------------------------------

function settingArg(argv, name) {
  const at = argv.indexOf(`--${name}`);
  const value = at === -1 ? undefined : argv[at + 1];
  if (value === undefined || value.trim() === "" || value.startsWith("${setting:")) return undefined;
  return value.trim();
}

function positiveInteger(value, fallback) {
  const n = Number.parseInt(value ?? "", 10);
  return Number.isInteger(n) && n > 0 ? n : fallback;
}

export function optionsFromArgs(argv) {
  return {
    command: settingArg(argv, "command") ?? DEFAULTS.command,
    maxAttempts: positiveInteger(settingArg(argv, "max-attempts"), DEFAULTS.maxAttempts),
    onlyWhenChanged: (settingArg(argv, "only-when-changed") ?? String(DEFAULTS.onlyWhenChanged)) !== "false",
    timeoutSeconds: positiveInteger(settingArg(argv, "timeout-seconds"), DEFAULTS.timeoutSeconds),
  };
}

async function readStdin() {
  let text = "";
  for await (const chunk of process.stdin) text += chunk;
  return text;
}

async function main() {
  let verdict;
  try {
    verdict = gate(JSON.parse(await readStdin()), optionsFromArgs(process.argv.slice(2)));
  } catch (error) {
    process.stderr.write(`test-gate: skipped, ${error.message}\n`);
    process.exit(0);
  }
  if (verdict.note) process.stderr.write(`${verdict.note}\n`);
  if (verdict.block) {
    process.stderr.write(`${verdict.reason}\n`);
    process.exit(BLOCK_EXIT_CODE);
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) main();
