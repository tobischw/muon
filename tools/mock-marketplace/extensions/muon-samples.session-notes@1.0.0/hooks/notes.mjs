#!/usr/bin/env node
// Session notes: one script for two command hooks.
// - Stop: writes or refreshes `.muon/notes/<date>-<thread>.md` in the worktree
//   with the agent's last reply and what changed in git. Only the block
//   between the auto markers is rewritten, so notes the agent or you added
//   above it survive.
// - SessionStart: prints `{"additionalContext": …}` with the newest notes.
// Never blocks; errors are a note on stderr and exit 0.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

export const NOTES_DIR = path.join(".muon", "notes");
export const AUTO_START = "<!-- session-notes:auto -->";
export const AUTO_END = "<!-- /session-notes:auto -->";
const DEFAULT_INJECT = 3;
const SUMMARY_MAX_CHARS = 4000;
const NOTE_MAX_CHARS = 2500;
const CONTEXT_MAX_CHARS = 6000;

/** The note file for a thread on a day: `.muon/notes/2026-12-05-ab12cd34.md`. */
export function notePath(cwd, sessionId, date = new Date()) {
  const day = [date.getFullYear(), date.getMonth() + 1, date.getDate()].map((n) => String(n).padStart(2, "0")).join("-");
  const thread = String(sessionId).replace(/[^\w-]/g, "").slice(0, 8) || "thread";
  return path.join(cwd, NOTES_DIR, `${day}-${thread}.md`);
}

/** Stop: write the auto block of this thread's note. Returns the file written. */
export function writeNote(input, now = new Date()) {
  const cwd = input.cwd ?? process.cwd();
  const file = notePath(cwd, input.session_id, now);
  const existing = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : `# Session notes, thread ${input.session_id}\n\n`;
  const auto = [AUTO_START, autoBlock(input, cwd, now), AUTO_END].join("\n");
  const start = existing.indexOf(AUTO_START);
  const end = existing.indexOf(AUTO_END);
  const next =
    start !== -1 && end > start
      ? existing.slice(0, start) + auto + existing.slice(end + AUTO_END.length)
      : `${existing.trimEnd()}\n\n${auto}\n`;
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, next);
  return file;
}

function autoBlock(input, cwd, now) {
  const summary = truncate((input.last_reply ?? "").trim(), SUMMARY_MAX_CHARS) || "(no reply)";
  const sections = [`_Updated ${now.toISOString()} by the session-notes hook._`, "", "## Summary", "", summary];
  const changed = git(cwd, ["status", "--porcelain"]);
  if (changed !== null) {
    sections.push("", "## Files changed", "", changed ? fence(changed) : "None.");
    const stat = git(cwd, ["diff", "--stat", "HEAD"]);
    if (stat) sections.push("", "## Diff stat", "", fence(stat));
  }
  return sections.join("\n");
}

/** SessionStart: the newest `count` notes as context, or `null` when there are none. */
export function recentNotesContext(cwd, count) {
  if (count <= 0) return null;
  const dir = path.join(cwd, NOTES_DIR);
  let files;
  try {
    files = fs
      .readdirSync(dir)
      .filter((name) => name.endsWith(".md"))
      .map((name) => ({ name, mtime: fs.statSync(path.join(dir, name)).mtimeMs }))
      .sort((a, b) => b.mtime - a.mtime || b.name.localeCompare(a.name))
      .slice(0, count);
  } catch {
    return null;
  }
  if (files.length === 0) return null;
  const notes = files.map(({ name }) => `### ${name}\n\n${truncate(fs.readFileSync(path.join(dir, name), "utf8").trim(), NOTE_MAX_CHARS)}`);
  const header = `Notes from recent threads in this project (newest first, from ${NOTES_DIR}). Use them for context; they may be out of date.`;
  return truncate([header, ...notes].join("\n\n"), CONTEXT_MAX_CHARS);
}

function git(cwd, args) {
  const result = spawnSync("git", args, { cwd, encoding: "utf8" });
  return result.status === 0 ? result.stdout.trimEnd() : null;
}

function fence(text) {
  return `\`\`\`text\n${text}\n\`\`\``;
}

function truncate(text, max) {
  return text.length <= max ? text : `${text.slice(0, max)}\n…(truncated)`;
}

/** `--inject N`; empty or unsubstituted values mean the default. */
export function injectCount(argv) {
  const at = argv.indexOf("--inject");
  const n = Number.parseInt(at === -1 ? "" : argv[at + 1] ?? "", 10);
  return Number.isInteger(n) && n >= 0 ? n : DEFAULT_INJECT;
}

async function readStdin() {
  let text = "";
  for await (const chunk of process.stdin) text += chunk;
  return text;
}

async function main() {
  try {
    const input = JSON.parse(await readStdin());
    if (input.hook_event_name === "Stop") {
      writeNote(input);
    } else if (input.hook_event_name === "SessionStart") {
      const context = recentNotesContext(input.cwd ?? process.cwd(), injectCount(process.argv.slice(2)));
      if (context) process.stdout.write(`${JSON.stringify({ additionalContext: context })}\n`);
    }
  } catch (error) {
    process.stderr.write(`session-notes: skipped, ${error.message}\n`);
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) main();
