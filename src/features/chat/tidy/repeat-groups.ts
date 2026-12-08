// Folds a run of tool calls into one line ("Ran 6 commands"), so an agent looking around reads as
// one step instead of a column of rows. Display only. Pure.
//
// A run is two or more calls of one family: reads; finds and searches; commands; web searches; page
// reads; or any other tool with itself. Families that only look around (all of those but the last)
// also run together, from three calls ("Ran 4 commands, read 2 files"): that's one phase of work.
// Thinking between them folds in with them, and so do failed calls (the line counts them). Anything
// else ends the run: another tool, prose, a card, a subagent, an edit or a write. Calls that change
// something (edits, writes) or show something (images, widgets, subagents) are never folded. When
// the turn ended on a failed call, that call stays its own row below the line, so the error the
// agent stopped on shows.
//
// While the agent works, a run it may still be adding to (only thinking follows it, or a call in it
// still runs) folds all but its newest calls, as "+N earlier". It folds fully once something else
// follows, or the agent stops.
import { artifactLabel } from "@/features/artifacts/kind";
import { ASK_EXTERNAL_TOOL } from "@/features/external/exchanges";
import { isScheduleCall } from "@/features/schedule/schedule";
import { TASKS_TOOL } from "@/features/tasks/tasks";
import { isShownAsWidget } from "@/features/widgets/item";
import { fileName } from "@/lib/path";
import type { ToolCall } from "@/lib/protocol";
import type { TranscriptItem } from "@/store/agents";
import { isAskUserCall } from "../items/questions";
import { callTitle, startsInBackground } from "../items/tool-title";
import { hostOf } from "../items/web-sources";
import { isCollapseCall } from "./collapse-call";

const MIN_RUN = 2;
/** A run of several families says less about each call, so it takes more of them to fold. */
const MIN_MIXED_RUN = 3;
/** Families that only look around: adjacent calls of any of them are one phase of work. */
const LOOKING = new Set(["read", "search", "run", "web_search", "web_fetch"]);
/** While a run grows, how many of its newest calls stay open below its line. */
const OPEN_TAIL = 2;

export interface RepeatRun {
  /** Transcript indexes, `start` through `end`. */
  start: number;
  end: number;
  /** "Read 4 files", "Ran 3 commands". */
  label: string;
  /** The distinct targets ("panel.html, panel.js"); absent when the label already names it. */
  detail?: string;
  /** The tool whose icon the line shows. */
  tool: string;
  /** Right-hand meta, like a single row's: the lines read. */
  count?: string;
  /** How many of its calls failed. */
  failed?: number;
}

type ToolItem = Extract<TranscriptItem, { kind: "tool" }>;

/** The runs of repeated calls within `from..to` that fold. `working`: the agent is running. */
export function repeatRuns(items: readonly TranscriptItem[], from: number, to: number, working: boolean): RepeatRun[] {
  const runs: RepeatRun[] = [];
  let i = from;
  while (i <= to) {
    const family = familyOf(items[i], working);
    if (!family) {
      i++;
      continue;
    }
    const calls = callsOfRun(items, i, to, phaseOf(family), working);
    const run = foldOf(items, calls, working);
    if (run) runs.push(run);
    i = calls[calls.length - 1] + 1;
  }
  return runs;
}

/** The indexes of the calls in the run starting at `start`: calls of its phase, with only thinking between. */
function callsOfRun(items: readonly TranscriptItem[], start: number, to: number, phase: string, working: boolean): number[] {
  const calls = [start];
  for (let j = start + 1; j <= to; j++) {
    if (items[j].kind === "thinking") continue;
    const family = familyOf(items[j], working);
    if (family === null || phaseOf(family) !== phase) break;
    calls.push(j);
  }
  return calls;
}

/** Which runs a family's calls join: looking-around families share one. */
function phaseOf(family: string): string {
  return LOOKING.has(family) ? "looking" : family;
}

/** What of a run folds: all of it, its earlier calls while it grows, or none when too short. */
function foldOf(items: readonly TranscriptItem[], calls: number[], working: boolean): RepeatRun | null {
  const last = calls[calls.length - 1];
  const growing = working && (onlyThinkingAfter(items, last) || calls.some((i) => (items[i] as ToolItem).result === null));
  if (growing) {
    const running = calls.findIndex((i) => (items[i] as ToolItem).result === null);
    const open = Math.min(calls.length - OPEN_TAIL, running === -1 ? Infinity : running);
    const earlier = calls.slice(0, Math.max(0, open));
    if (!longEnough(items, earlier)) return null;
    return { ...fold(items, earlier), label: `+${earlier.length} earlier` };
  }
  const kept = endedTurnOnFailure(items, last, working) ? calls.slice(0, -1) : calls;
  return longEnough(items, kept) ? fold(items, kept) : null;
}

function longEnough(items: readonly TranscriptItem[], calls: number[]): boolean {
  const families = new Set(calls.map((i) => callFamily((items[i] as ToolItem).call)));
  return calls.length >= (families.size > 1 ? MIN_MIXED_RUN : MIN_RUN);
}

function fold(items: readonly TranscriptItem[], calls: number[]): RepeatRun {
  const run = calls.map((i) => items[i] as ToolItem);
  const failed = run.filter((item) => item.result?.ok === false).length;
  const families = countFamilies(run);
  const [family] = families.keys();
  const line = families.size === 1 ? describe(family, run) : describeMixed(families);
  return {
    start: calls[0],
    end: calls[calls.length - 1],
    tool: mostCalled(run),
    ...line,
    ...(failed > 0 && { failed }),
  };
}

function onlyThinkingAfter(items: readonly TranscriptItem[], index: number): boolean {
  return items.slice(index + 1).every((item) => item.kind === "thinking");
}

/**
 * Whether the call at `index` failed and was the last thing its turn did: nothing but thinking,
 * notices and the turn's own markers follow it before the turn ends.
 */
function endedTurnOnFailure(items: readonly TranscriptItem[], index: number, working: boolean): boolean {
  const call = items[index];
  if (call.kind !== "tool" || call.result?.ok !== false) return false;
  for (const item of items.slice(index + 1)) {
    switch (item.kind) {
      case "thinking":
      case "notice":
      case "hook":
      case "checkpoint":
        continue;
      case "turnEnd":
      case "outcome":
      case "user":
        return true;
      default:
        return false;
    }
  }
  return !working;
}

/**
 * Which run a call can join, or null when it stays its own row. A call still running joins while
 * the agent works (it holds its run open); one cut off by a stop never finishes, so it doesn't.
 * A failed call joins: the line counts it.
 */
function familyOf(item: TranscriptItem, working: boolean): string | null {
  if (item.kind !== "tool" || isShownAsWidget(item)) return null;
  const { call, result } = item;
  if (result === null ? !working : result.patch || result.images.length > 0) return null;
  if (call.childAgentId || ownsItsRow(call) || CHANGES.has(call.name)) return null;
  // A started background process has its own status line under the row.
  if (startsInBackground(call)) return null;
  return callFamily(call);
}

function callFamily(call: ToolCall): string {
  switch (call.name) {
    case "read_file":
      return "read";
    case "glob":
    case "grep":
      return "search";
    case "bash":
      return "run";
    default:
      return call.name;
  }
}

/** Tools that change files: each stays its own row, so what changed shows. */
const CHANGES = new Set(["edit_file", "write_file"]);

/** Engine tools that show as something else (a question, the task list, a fold, a reply…). */
function ownsItsRow(call: ToolCall): boolean {
  return isAskUserCall(call) || isCollapseCall(call) || isScheduleCall(call) || call.name === TASKS_TOOL || call.name === ASK_EXTERNAL_TOOL;
}

// ---- The line ----------------------------------------------------------------------------------

function describe(family: string, run: ToolItem[]): Pick<RepeatRun, "label" | "detail" | "count"> {
  const n = run.length;
  switch (family) {
    case "read":
      return { ...counted("Read", distinct(run.map(readTarget)), n, "files"), count: linesRead(run) };
    case "search":
      return { ...counted("Searched", distinct(run.map(target)), n, "patterns") };
    case "run":
      // What each command was for, as its own row says it, rather than the command lines.
      return { label: `Ran ${n} commands`, detail: distinct(run.map((item) => callTitle(item.call))).join(", ") };
    case "web_search":
      return { label: `Searched the web ${n} times`, detail: distinct(run.map(target)).join(", ") };
    case "web_fetch":
      return { label: `Fetched ${n} pages`, detail: distinct(run.map((item) => hostOf(target(item)))).join(", ") };
    default: {
      const titles = distinct(run.map((item) => callTitle(item.call)));
      if (titles.length === 1) return { label: `${titles[0]} ${n} times` };
      return { label: titles[0], detail: `+${n - 1} more` };
    }
  }
}

/** How a mixed run counts each family, in its own words. */
const COUNTED: Record<string, (n: number) => string> = {
  run: (n) => (n === 1 ? "ran a command" : `ran ${n} commands`),
  read: (n) => (n === 1 ? "read a file" : `read ${n} files`),
  search: (n) => (n === 1 ? "searched the code" : `searched the code ${n} times`),
  web_search: (n) => (n === 1 ? "searched the web" : `searched the web ${n} times`),
  web_fetch: (n) => (n === 1 ? "fetched a page" : `fetched ${n} pages`),
};

/** "Ran 4 commands, read 2 files": each family's count, in the order the run first used it. */
function describeMixed(families: Map<string, number>): Pick<RepeatRun, "label"> {
  const parts = [...families].map(([family, n]) => COUNTED[family](n));
  const label = parts.join(", ");
  return { label: label.charAt(0).toUpperCase() + label.slice(1) };
}

/** How many calls of each family a run made, in the order it first made them. */
function countFamilies(run: ToolItem[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const { call } of run) counts.set(callFamily(call), (counts.get(callFamily(call)) ?? 0) + 1);
  return counts;
}

/** The tool a run called most, for its icon; the earliest on a tie. */
function mostCalled(run: ToolItem[]): string {
  const counts = new Map<string, number>();
  for (const { call } of run) counts.set(call.name, (counts.get(call.name) ?? 0) + 1);
  return [...counts].reduce((best, next) => (next[1] > best[1] ? next : best))[0];
}

/** "Read 4 files", or "Read panel.js 2 times" when it's the same one. */
function counted(verb: string, targets: string[], n: number, plural: string): Pick<RepeatRun, "label" | "detail"> {
  if (targets.length === 1) return { label: `${verb} ${targets[0]} ${n} times` };
  return { label: `${verb} ${targets.length} ${plural}`, detail: targets.join(", ") };
}

/** A title's first word, e.g. "Read" in "Read src/a.ts". */
function verbOf(call: ToolCall): string {
  return call.title.split(" ")[0];
}

/** What a call acts on: its title after the verb. */
function target(item: ToolItem): string {
  return item.call.title.slice(verbOf(item.call).length).trim();
}

/** The file a read opened, by name: "Read parse in src/a.ts" → "a.ts". */
function readTarget(item: ToolItem): string {
  const rest = target(item);
  const path = rest.includes(" in ") ? rest.slice(rest.lastIndexOf(" in ") + 4) : rest;
  return fileName(artifactLabel(path));
}

function distinct(values: string[]): string[] {
  return [...new Set(values)];
}

/**
 * The lines the reads returned, summed from their summaries ("82 lines", "lines 120–180",
 * "outline · lines 1–80"); "unchanged" sent none. Absent when there's nothing to count.
 */
function linesRead(run: ToolItem[]): string | undefined {
  let total = 0;
  for (const { result } of run) {
    const summary = result?.summary ?? "";
    const range = /lines (\d+)[–-](\d+)/.exec(summary);
    const count = /^(\d+) lines?$/.exec(summary);
    if (range) total += Number(range[2]) - Number(range[1]) + 1;
    else if (count) total += Number(count[1]);
  }
  return total > 0 ? `${total} ${total === 1 ? "line" : "lines"}` : undefined;
}
