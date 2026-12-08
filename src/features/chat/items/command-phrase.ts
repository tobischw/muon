// A few plain words for a shell command, for rows whose agent didn't describe the call itself:
// `git status --short` → "Check git status", `pnpm test` → "Run tests". A chain says its main step
// ("Check git status and more"); setup around it (cd, mkdir, rm) shows only when that's all there
// is. Display only. Pure.
import { programName, programPhrase, type Nested, type Phrase, type PhraseKind } from "./program-phrases";
import { pipelines, type Pipeline, type SimpleCommand } from "./shell-words";

/** Several commands of one kind, said once. */
const ALL_OF_KIND: Record<PhraseKind, (n: number) => string> = {
  read: (n) => `Read ${n} files`,
  list: () => "List files",
  version: () => "Check tool versions",
  repo: () => "Check repo status",
};

/** Longest two steps get as one phrase before the second is "and more". */
const MAX_PAIR_CHARS = 48;
/** How deep commands nest (`bash -c "npx …"`) before the phrase stops looking. */
const MAX_DEPTH = 4;
const FALLBACK = "Run a command";

export function commandPhrase(command: string): string {
  return linePhrase(command, 0)?.text ?? FALLBACK;
}

function linePhrase(line: string, depth: number): Phrase | null {
  const phrases = pipelines(line).flatMap((pipeline) => pipelinePhrase(pipeline, depth) ?? []);
  const major = phrases.filter((phrase) => !phrase.minor);
  return combined(distinct(major.length > 0 ? major : phrases));
}

function combined(phrases: Phrase[]): Phrase | null {
  const [first, second] = phrases;
  if (!first || !second) return first ?? null;
  const kind = first.kind;
  if (kind && phrases.every((phrase) => phrase.kind === kind)) return { text: ALL_OF_KIND[kind](phrases.length), kind };
  const minor = phrases.every((phrase) => phrase.minor);
  const pair = `${first.text} and ${lowerFirst(second.text)}`;
  if (phrases.length === 2 && pair.length <= MAX_PAIR_CHARS) return { text: pair, minor };
  return { text: `${first.text} and more`, minor };
}

/** Commands that only feed text to the next one (`echo … | jq`): the next one says more. */
const FEEDERS = new Set(["echo", "printf"]);

function pipelinePhrase(pipeline: Pipeline, depth: number): Phrase | null {
  const [first, next] = pipeline.map(unwrapped).filter((command) => command.words.length > 0);
  if (!first) return null;
  if (next && FEEDERS.has(programName(first.words[0]))) return simplePhrase(next, depth);
  return simplePhrase(first, depth);
}

function simplePhrase(command: SimpleCommand, depth: number): Phrase | null {
  const [head, ...args] = command.words;
  return programPhrase(programName(head), args, command, nested(depth));
}

function nested(depth: number): Nested {
  if (depth >= MAX_DEPTH) return { words: () => null, line: () => ({ text: FALLBACK }) };
  return {
    words: (words) => {
      const command = unwrapped({ words, writes: [], fedText: false });
      return command.words.length > 0 ? simplePhrase(command, depth + 1) : null;
    },
    line: (line) => linePhrase(line, depth + 1) ?? { text: FALLBACK },
  };
}

// ---- Wrappers ----------------------------------------------------------------------------------

/** Programs that run the command after them, with their flags that take a value. */
const WRAPPERS: Record<string, { valued?: string[]; positional?: number }> = {
  sudo: { valued: ["-u", "-g", "-C", "-h", "-p"] },
  doas: { valued: ["-u"] },
  env: { valued: ["-u", "-C", "-S"] },
  nice: { valued: ["-n"] },
  xargs: { valued: ["-I", "-n", "-P", "-L", "-d", "-E", "-s", "-a"] },
  timeout: { valued: ["-s", "-k", "--signal", "--kill-after"], positional: 1 },
  gtimeout: { valued: ["-s", "-k", "--signal", "--kill-after"], positional: 1 },
  watch: { valued: ["-n", "-d"] },
  nohup: {},
  exec: {},
  time: {},
  noglob: {},
  caffeinate: {},
  stdbuf: {},
  command: {},
  builtin: {},
};

/** `FOO=1 bar`: variables set for one command. */
const ASSIGNMENT = /^[A-Za-z_]\w*=/;

/** The command a wrapper runs, without variables set for it: `CI=1 sudo -u me pnpm i` → `pnpm i`. */
function unwrapped(command: SimpleCommand): SimpleCommand {
  let words = command.words;
  for (;;) {
    while (words.length > 0 && ASSIGNMENT.test(words[0])) words = words.slice(1);
    const name = programName(words[0] ?? "");
    const wrapper = Object.hasOwn(WRAPPERS, name) ? WRAPPERS[name] : undefined;
    // `command -v node` looks a program up rather than running it.
    if (!wrapper || ((name === "command" || name === "builtin") && words[1]?.startsWith("-"))) break;
    let i = 1;
    while (words[i]?.startsWith("-")) i += wrapper.valued?.includes(words[i]) ? 2 : 1;
    while (i < words.length && ASSIGNMENT.test(words[i])) i++;
    i += wrapper.positional ?? 0;
    // A wrapper on its own (`env`, `time`) is the command.
    if (i >= words.length) break;
    words = words.slice(i);
  }
  return { ...command, words };
}

// ---- Words -------------------------------------------------------------------------------------

function distinct(phrases: Phrase[]): Phrase[] {
  const seen = new Set<string>();
  return phrases.filter((phrase) => !seen.has(phrase.text) && seen.add(phrase.text));
}

function lowerFirst(text: string): string {
  return text.charAt(0).toLowerCase() + text.slice(1);
}
