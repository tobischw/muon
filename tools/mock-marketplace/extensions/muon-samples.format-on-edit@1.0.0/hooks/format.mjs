#!/usr/bin/env node
// Format on edit: a PostToolUse command hook for edit_file and write_file.
// Finds the project's formatter for the edited file, runs it, and tells the
// agent (through `additionalContext`) when the file changed. Never blocks:
// anything that goes wrong is a note on stderr and exit 0.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const FORMAT_TIMEOUT_MS = 25_000;

const PRETTIER_EXTENSIONS = new Set([
  ".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".mts", ".cts",
  ".json", ".css", ".scss", ".less", ".html", ".vue", ".svelte",
  ".md", ".mdx", ".yaml", ".yml", ".graphql",
]);

const PRETTIER_CONFIGS = [
  ".prettierrc", ".prettierrc.json", ".prettierrc.yaml", ".prettierrc.yml", ".prettierrc.json5",
  ".prettierrc.js", ".prettierrc.cjs", ".prettierrc.mjs", ".prettierrc.toml",
  "prettier.config.js", "prettier.config.cjs", "prettier.config.mjs", "prettier.config.ts",
];

/**
 * The formatter for `file`, or `null`.
 * @returns {{ name: string, command: string, args: string[] } | null}
 */
export function detectFormatter(file, cwd) {
  const ext = path.extname(file).toLowerCase();
  const dirs = ancestors(path.dirname(file), cwd);
  if (PRETTIER_EXTENSIONS.has(ext)) return prettier(file, dirs);
  if (ext === ".rs") return rustfmt(file, dirs);
  if (ext === ".py") return tool("ruff", ["format", file], dirs, ".venv/bin/ruff");
  if (ext === ".go") return tool("gofmt", ["-w", file], dirs);
  return null;
}

/** Prettier, only for projects that use it: a config file or prettier in package.json. */
function prettier(file, dirs) {
  const usesPrettier = dirs.some(
    (dir) => PRETTIER_CONFIGS.some((name) => fs.existsSync(path.join(dir, name))) || packageMentionsPrettier(dir),
  );
  if (!usesPrettier) return null;
  return tool("prettier", ["--write", file], dirs, "node_modules/.bin/prettier");
}

function packageMentionsPrettier(dir) {
  const pkg = readJson(path.join(dir, "package.json"));
  if (!pkg) return false;
  return "prettier" in pkg || "prettier" in (pkg.devDependencies ?? {}) || "prettier" in (pkg.dependencies ?? {});
}

/** rustfmt with the crate's edition, only inside a Cargo project. */
function rustfmt(file, dirs) {
  const manifests = dirs.map((dir) => path.join(dir, "Cargo.toml")).filter((p) => fs.existsSync(p));
  if (manifests.length === 0) return null;
  const edition = manifests.map(readEdition).find(Boolean) ?? "2021";
  return tool("rustfmt", ["--edition", edition, file], dirs);
}

/** `edition = "2024"` in a package or `[workspace.package]` table. */
function readEdition(cargoToml) {
  const text = fs.readFileSync(cargoToml, "utf8");
  return text.match(/^\s*edition\s*=\s*"(\d{4})"/m)?.[1];
}

/** A formatter found in the project (`localBin`, relative to a project folder) or on PATH. */
function tool(name, args, dirs, localBin) {
  const local = localBin && dirs.map((dir) => path.join(dir, localBin)).find(isExecutable);
  const command = local ?? findOnPath(name);
  return command ? { name, command, args } : null;
}

/** `from` and its parents up to and including `stop` (the worktree), nearest first. */
function ancestors(from, stop) {
  const dirs = [];
  let dir = path.resolve(from);
  const root = path.resolve(stop);
  while (true) {
    dirs.push(dir);
    if (dir === root || !dir.startsWith(root)) break;
    const parent = path.dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  return dirs;
}

function findOnPath(name) {
  return (process.env.PATH ?? "")
    .split(path.delimiter)
    .filter(Boolean)
    .map((dir) => path.join(dir, name))
    .find(isExecutable);
}

function isExecutable(file) {
  try {
    fs.accessSync(file, fs.constants.X_OK);
    return fs.statSync(file).isFile();
  } catch {
    return false;
  }
}

function readJson(file) {
  try {
    return JSON.parse(fs.readFileSync(file, "utf8"));
  } catch {
    return null;
  }
}

function hashFile(file) {
  return createHash("sha256").update(fs.readFileSync(file)).digest("hex");
}

/**
 * Format the file a PostToolUse input names.
 * @returns {object} The hook output: `{}` or `{ additionalContext }`.
 */
export function formatEditedFile(input) {
  const { cwd = process.cwd(), tool_input: toolInput = {}, tool_response: response } = input;
  if (response?.is_error || typeof toolInput.path !== "string") return {};
  const file = path.resolve(cwd, toolInput.path);
  if (!fs.existsSync(file)) return {};
  const formatter = detectFormatter(file, cwd);
  if (!formatter) return {};

  const before = hashFile(file);
  try {
    execFileSync(formatter.command, formatter.args, { cwd, timeout: FORMAT_TIMEOUT_MS, stdio: ["ignore", "ignore", "pipe"] });
  } catch (error) {
    const detail = error.stderr?.toString().trim().split("\n")[0] ?? error.message;
    process.stderr.write(`format-on-edit: ${formatter.name} failed on ${toolInput.path}: ${detail}\n`);
    return {};
  }
  if (hashFile(file) === before) return {};
  const rel = path.relative(cwd, file);
  return {
    additionalContext: `${formatter.name} reformatted ${rel} after your edit. Re-read it before editing it again, so old_string matches.`,
  };
}

/** `--enabled false` turns the hook off; empty or unsubstituted values mean the default (on). */
export function isEnabled(argv) {
  const at = argv.indexOf("--enabled");
  return at === -1 || argv[at + 1] !== "false";
}

async function readStdin() {
  let text = "";
  for await (const chunk of process.stdin) text += chunk;
  return text;
}

async function main() {
  if (!isEnabled(process.argv.slice(2))) return;
  try {
    const output = formatEditedFile(JSON.parse(await readStdin()));
    if (Object.keys(output).length > 0) process.stdout.write(`${JSON.stringify(output)}\n`);
  } catch (error) {
    process.stderr.write(`format-on-edit: skipped, ${error.message}\n`);
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) main();
