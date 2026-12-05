// Folds a run of the same kind of tool call into one line ("Read 4 files"), so an agent looking
// around reads as one step instead of a column of rows. Display only. Pure.
//
// A run is two or more adjacent calls of one family: reads; finds and searches; commands; or any
// other tool with itself. Anything between them ends the run (prose, thinking, another tool, a
// card), and so does a failed call, which stays its own row so its error shows. Calls that change
// something (edits, writes) or show something (images, widgets, subagents) are never folded.
//
// While the agent works, a run it may still be adding to stays open: one at the end of the
// transcript, or one with a call still running. It folds once something else follows it, or the
// agent stops.
import { artifactLabel } from "@/features/artifacts/kind";
import { ASK_EXTERNAL_TOOL } from "@/features/external/exchanges";
import { isScheduleCall } from "@/features/schedule/schedule";
import { TASKS_TOOL } from "@/features/tasks/tasks";
import { isShownAsWidget } from "@/features/widgets/item";
import { fileName } from "@/lib/path";
import type { ToolCall } from "@/lib/protocol";
import type { TranscriptItem } from "@/store/agents";
import { isAskUserCall } from "../items/questions";
import { isCollapseCall } from "./collapse-call";

const MIN_RUN = 2;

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
}

type ToolItem = Extract<TranscriptItem, { kind: "tool" }>;

/** The finished runs of repeated calls within `from..to`. `working`: the agent is running. */
export function repeatRuns(items: readonly TranscriptItem[], from: number, to: number, working: boolean): RepeatRun[] {
  const runs: RepeatRun[] = [];
  let i = from;
  while (i <= to) {
    const family = familyOf(items[i], working);
    if (!family) {
      i++;
      continue;
    }
    let end = i;
    while (end < to && familyOf(items[end + 1], working) === family) end++;
    const run = items.slice(i, end + 1) as ToolItem[];
    const live = working && (end === items.length - 1 || run.some((item) => item.result === null));
    if (run.length >= MIN_RUN && !live) runs.push({ start: i, end, tool: run[0].call.name, ...describe(family, run) });
    i = end + 1;
  }
  return runs;
}

/**
 * Which run a call can join, or null when it stays its own row. A call still running joins while
 * the agent works (it holds its run open); one cut off by a stop never finishes, so it doesn't.
 */
function familyOf(item: TranscriptItem, working: boolean): string | null {
  if (item.kind !== "tool" || isShownAsWidget(item)) return null;
  const { call, result } = item;
  if (result === null ? !working : !result.ok || result.patch || result.images.length > 0) return null;
  if (call.childAgentId || ownsItsRow(call)) return null;
  switch (call.name) {
    case "read_file":
      return "read";
    case "glob":
    case "grep":
      return "search";
    case "bash":
      // A started background process has its own status line under the row.
      return verbOf(call) === "Run" ? "run" : null;
    default:
      return call.name;
  }
}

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
      return { label: `Ran ${n} commands`, detail: distinct(run.map(target)).join(", ") };
    case "web_search":
      return { label: `Searched the web ${n} times`, detail: distinct(run.map(target)).join(", ") };
    case "web_fetch":
      return { label: `Fetched ${n} pages`, detail: distinct(run.map(target)).join(", ") };
    default: {
      const titles = distinct(run.map((item) => item.call.title));
      if (titles.length === 1) return { label: `${titles[0]} ${n} times` };
      return { label: titles[0], detail: `+${n - 1} more` };
    }
  }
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
