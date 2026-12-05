#!/usr/bin/env node
// A Claude Code PreToolUse hook: blocks git commands that skip git hooks
// (`git commit --no-verify`, `git commit -n`, `git push --no-verify`).
// Exit 2 with the reason on stderr blocks the call; anything else lets it run.
// Works under Claude Code (tool "Bash") and Muon (tool "bash").

import { pathToFileURL } from "node:url";

const BLOCK_EXIT_CODE = 2;

/** The reason to block `command`, or `null` to let it run. */
export function skipsGitHooks(command) {
  for (const segment of command.split(/&&|\|\||[;|\n]/)) {
    const tokens = segment.trim().split(/\s+/);
    const gitAt = tokens.indexOf("git");
    if (gitAt === -1) continue;
    const subcommand = tokens.slice(gitAt + 1).find((t) => !t.startsWith("-"));
    const args = tokens.slice(gitAt + 1);
    const noVerify = args.includes("--no-verify");
    const shortN = subcommand === "commit" && args.some((a) => /^-[a-zA-Z]*n[a-zA-Z]*$/.test(a));
    if ((subcommand === "commit" || subcommand === "push") && (noVerify || shortN)) {
      return `\`git ${subcommand}\` with --no-verify skips the repository's git hooks. Run it without the flag and fix whatever the hook reports.`;
    }
  }
  return null;
}

async function main() {
  let text = "";
  for await (const chunk of process.stdin) text += chunk;
  let reason = null;
  try {
    const input = JSON.parse(text);
    if (/^bash$/i.test(input.tool_name ?? "")) reason = skipsGitHooks(String(input.tool_input?.command ?? ""));
  } catch (error) {
    process.stderr.write(`no-verify hook: skipped, ${error.message}\n`);
  }
  if (reason) {
    process.stderr.write(`${reason}\n`);
    process.exit(BLOCK_EXIT_CODE);
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) main();
