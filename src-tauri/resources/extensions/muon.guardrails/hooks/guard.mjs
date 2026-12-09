#!/usr/bin/env node
// Guardrails (bundled with Muon, from the muon-samples.guardrails demo): a
// PreToolUse command hook. Reads the hook input as JSON on stdin; exits 2
// with the reason on stderr to block the call, 0 to let it run. Any error
// inside the hook fails open (exit 0) with a note on stderr. The manifest
// marks it persistent, so Muon keeps one process running and sends it one
// input per line instead (see `serve`), sparing Node's start-up per call.
//
// On by default, so the default rules only catch what is almost never
// intended. Rules marked `strict` have real uses and run only with
// `guardrails.strict`.

import { execFileSync } from "node:child_process";
import path from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";

const BLOCK_EXIT_CODE = 2;

/** Bash command rules: each `test` gets the whole command and its segments. */
const COMMAND_RULES = [
  {
    id: "rm-rf-root",
    reason: "it recursively deletes the filesystem root or your home folder",
    test: ({ segments }) => segments.some(isRecursiveRemoveOfRootOrHome),
  },
  {
    id: "pipe-to-shell",
    strict: true,
    reason: "it pipes a download straight into a shell; download the script, read it, then run it",
    test: ({ command }) =>
      /\b(curl|wget)\b[^|;&]*\|\s*(sudo\s+)?(ba|z|da|k|fi)?sh\b/.test(command) ||
      /\b(ba|z|da|k)?sh\s+<\(\s*(curl|wget)\b/.test(command),
  },
  {
    id: "drop-database",
    strict: true,
    reason: "it drops a database, schema or table",
    test: ({ command }) => /\bdrop\s+(database|schema|table)\b/i.test(command),
  },
  {
    id: "mkfs",
    reason: "it formats a disk",
    test: ({ command }) => /(^|[\s;&|])mkfs(\.\w+)?\b/.test(command),
  },
  {
    id: "dd-to-device",
    reason: "it writes raw bytes to a device",
    test: ({ command }) => /(^|[\s;&|])dd\b[^;&|]*\bof=\/dev\//.test(command),
  },
  {
    id: "fork-bomb",
    reason: "it is a fork bomb",
    test: ({ command }) => /:\s*\(\s*\)\s*\{\s*:\s*\|\s*:\s*&\s*\}\s*;\s*:/.test(command),
  },
];

/** Files agents may not edit or write, tested against the path relative to cwd. */
const PATH_RULES = [
  {
    id: "env-file",
    reason: "it is an environment file that usually holds secrets",
    test: (rel, base) => /^\.env(\..+)?$/.test(base) && !/^\.env\.(example|sample|template)$/.test(base),
  },
  { id: "pem", reason: "it is a certificate or private key", test: (rel, base) => base.endsWith(".pem") },
  { id: "ssh-key", reason: "it is an SSH key", test: (rel, base) => /^id_(rsa|dsa|ecdsa|ed25519)/.test(base) },
  { id: "credentials", reason: "it holds credentials", test: (rel, base) => base === "credentials.json" },
  {
    id: "aws-credentials",
    reason: "it holds AWS credentials",
    test: (rel) => rel === ".aws/credentials" || rel.endsWith("/.aws/credentials"),
  },
  { id: "secrets-file", reason: "it is a secrets file", test: (rel, base) => /^secrets\./.test(base) },
];

const ROOT_OR_HOME_TARGETS = new Set(["/", "/*", "/.", "~", "~/", "~/*", "$HOME", "$HOME/", "$HOME/*", "${HOME}", "${HOME}/"]);

/**
 * Decide whether a tool call may run.
 * @returns {{ blocked: false } | { blocked: true, rule: string, reason: string }}
 */
export function evaluate(input, options = {}) {
  const { tool_name: tool, tool_input: toolInput = {}, cwd = process.cwd() } = input;
  if (tool === "bash") return evaluateCommand(String(toolInput.command ?? ""), cwd, options);
  if (tool === "edit_file" || tool === "write_file") return evaluatePath(String(toolInput.path ?? ""), cwd, options);
  return { blocked: false };
}

export function evaluateCommand(command, cwd, { strict = false, extraCommands = [], allowForcePush = false } = {}) {
  const segments = splitSegments(command);
  for (const rule of COMMAND_RULES.filter((r) => strict || !r.strict)) {
    if (rule.test({ command, segments })) return block(rule.id, `this command was blocked because ${rule.reason}`);
  }
  if (!allowForcePush && segments.some((tokens) => isForcePushToMain(tokens, cwd))) {
    return block("force-push-main", "this command was blocked because it force-pushes to main or master; push to a branch instead");
  }
  for (const pattern of extraCommands) {
    const regex = compile(pattern);
    if (regex?.test(command)) return block("custom", `this command was blocked because it matches the blocked pattern /${pattern}/`);
  }
  return { blocked: false };
}

export function evaluatePath(filePath, cwd, { extraPaths = [] } = {}) {
  if (!filePath) return { blocked: false };
  const absolute = path.resolve(cwd, filePath);
  const rel = path.relative(cwd, absolute).split(path.sep).join("/");
  const base = path.basename(absolute);
  for (const rule of PATH_RULES) {
    if (rule.test(rel, base)) return block(rule.id, `writing ${rel} was blocked because ${rule.reason}`);
  }
  for (const glob of extraPaths) {
    const regex = globToRegExp(glob);
    const subject = glob.includes("/") ? rel : base;
    if (regex.test(subject)) return block("custom", `writing ${rel} was blocked because it matches the protected path ${glob}`);
  }
  return { blocked: false };
}

function block(rule, reason) {
  return { blocked: true, rule, reason };
}

/** Split on `;`, `&&`, `||`, `|` and newlines; each segment becomes unquoted tokens. */
function splitSegments(command) {
  return command
    .split(/\|\||&&|[;|\n]/)
    .map((segment) => segment.trim().split(/\s+/).filter(Boolean).map(unquote))
    .filter((tokens) => tokens.length > 0);
}

function unquote(token) {
  return token.replace(/^['"]|['"]$/g, "");
}

/** Drop leading `sudo`, `env`, `command`, `time` and `VAR=value` words. */
function program(tokens) {
  let i = 0;
  while (i < tokens.length && (/^(sudo|env|command|time|nohup)$/.test(tokens[i]) || /^\w+=/.test(tokens[i]))) i++;
  return tokens.slice(i);
}

function isRecursiveRemoveOfRootOrHome(segment) {
  const [name, ...args] = program(segment);
  if (name !== "rm") return false;
  if (args.includes("--no-preserve-root")) return true;
  const flags = args.filter((a) => a.startsWith("-"));
  const recursive = flags.some((f) => f === "--recursive" || (/^-[^-]/.test(f) && /[rR]/.test(f)));
  const targets = args.filter((a) => !a.startsWith("-"));
  return recursive && targets.some((t) => ROOT_OR_HOME_TARGETS.has(t));
}

function isForcePushToMain(segment, cwd) {
  const [name, ...args] = program(segment);
  if (name !== "git") return false;
  const pushAt = args.indexOf("push");
  if (pushAt === -1) return false;
  const pushArgs = args.slice(pushAt + 1);
  const forceFlag = pushArgs.some((a) => a === "--force" || (/^-[^-]/.test(a) && a.includes("f")));
  const refspecs = pushArgs.filter((a) => !a.startsWith("-")).slice(1); // the first is the remote
  const forceRefspec = refspecs.some((r) => r.startsWith("+") && targetsMain(r));
  if (forceRefspec) return true;
  if (!forceFlag) return false;
  if (refspecs.length > 0) return refspecs.some(targetsMain);
  return isMainBranch(currentBranch(cwd));
}

function targetsMain(refspec) {
  const destination = refspec.replace(/^\+/, "").split(":").pop();
  return isMainBranch(destination.replace(/^refs\/heads\//, ""));
}

function isMainBranch(branch) {
  return branch === "main" || branch === "master";
}

function currentBranch(cwd) {
  try {
    return execFileSync("git", ["rev-parse", "--abbrev-ref", "HEAD"], { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
  } catch {
    return "";
  }
}

function compile(pattern) {
  try {
    return new RegExp(pattern);
  } catch {
    process.stderr.write(`guardrails: ignoring invalid pattern /${pattern}/\n`);
    return null;
  }
}

export function globToRegExp(glob) {
  let source = "";
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i];
    if (c === "*" && glob[i + 1] === "*") {
      source += ".*";
      i++;
      if (glob[i + 1] === "/") i++;
    } else if (c === "*") source += "[^/]*";
    else if (c === "?") source += "[^/]";
    else source += c.replace(/[.+^${}()|[\]\\]/g, "\\$&");
  }
  return new RegExp(`^${source}$`);
}

// ---- Settings arrive as arguments (the manifest passes environment variables) ----

/** `--name value` from argv (the manifest passes `"$MUON_SETTING_…"`); empty values count as absent. */
export function settingArg(argv, name) {
  const at = argv.indexOf(`--${name}`);
  const value = at === -1 ? undefined : argv[at + 1];
  if (value === undefined || value.trim() === "") return undefined;
  return value;
}

function lines(value) {
  return (value ?? "").split("\n").map((l) => l.trim()).filter(Boolean);
}

export function optionsFromArgs(argv) {
  return {
    strict: settingArg(argv, "strict") === "true",
    extraCommands: lines(settingArg(argv, "extra-commands")),
    extraPaths: lines(settingArg(argv, "extra-paths")),
    allowForcePush: settingArg(argv, "allow-force-push") === "true",
  };
}

async function readStdin() {
  let text = "";
  for await (const chunk of process.stdin) text += chunk;
  return text;
}

/**
 * How a run with `text` as its input ends, as a hook's exit code, stdout and stderr.
 * Any error inside the hook fails open (exit 0) with a note on stderr.
 */
export function answer(text, options) {
  let verdict;
  try {
    verdict = evaluate(JSON.parse(text), options);
  } catch (error) {
    return { exitCode: 0, stdout: "", stderr: `guardrails: skipped, ${error.message}\n` };
  }
  if (verdict.blocked) {
    return { exitCode: BLOCK_EXIT_CODE, stdout: "", stderr: `Guardrails (${verdict.rule}): ${verdict.reason}.\n` };
  }
  return { exitCode: 0, stdout: "", stderr: "" };
}

/** Persistent (`MUON_HOOK_PERSISTENT`): one input per line on stdin, one answer per line on stdout. */
async function serve(options) {
  const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });
  for await (const line of lines) {
    if (line.trim()) process.stdout.write(`${JSON.stringify(answer(line, options))}\n`);
  }
}

async function main() {
  const options = optionsFromArgs(process.argv.slice(2));
  if (process.env.MUON_HOOK_PERSISTENT === "1") return serve(options);
  const { exitCode, stderr } = answer(await readStdin(), options);
  process.stderr.write(stderr);
  process.exit(exitCode);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) main();
