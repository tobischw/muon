// Consecutive one-line steps (tool calls, thinking, hooks, folded groups) sit close together as
// one block; prose and cards keep the transcript's wider spacing. Pure.
import type { TranscriptItem } from "@/store/agents";
import { showsAsCard } from "./items/media/screenshots";
import type { TranscriptEntry } from "./tidy/groups";

export type EntryRun = { kind: "steps"; entries: TranscriptEntry[] } | { kind: "single"; entry: TranscriptEntry };

/** Whether an entry shows as a single quiet line. */
export function isStepLine(entry: TranscriptEntry): boolean {
  return entry.kind === "group" || isStepItem(entry.item);
}

function isStepItem(item: TranscriptItem): boolean {
  switch (item.kind) {
    case "thinking":
    case "hook":
      return true;
    case "tool":
      return !item.call.childAgentId && !showsAsCard(item.call, item.result);
    default:
      return false;
  }
}

/** The entries in order, with each run of step lines gathered into one block. */
export function entryRuns(entries: readonly TranscriptEntry[]): EntryRun[] {
  const runs: EntryRun[] = [];
  for (const entry of entries) {
    const last = runs.at(-1);
    if (!isStepLine(entry)) runs.push({ kind: "single", entry });
    else if (last?.kind === "steps") last.entries.push(entry);
    else runs.push({ kind: "steps", entries: [entry] });
  }
  return runs;
}

/** A stable key for a run of steps: it only grows at its end, so its first entry names it. */
export function runKey(run: Extract<EntryRun, { kind: "steps" }>): string {
  const first = run.entries[0];
  return `run:${first.kind === "group" ? first.group.key : first.item.key}`;
}
