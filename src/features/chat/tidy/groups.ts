// Folds runs of superseded steps into one transcript line, so the user sees the result rather than
// the churn. Display only: the transcript itself is never changed. Pure.
//
// Two sources, merged: runs the agent folded itself with `collapse_steps` (its summary labels the
// line), and, when enabled, runs found automatically where one file was rewritten over and over
// in a turn (write, look, rewrite…). Nothing the user must see or act on is ever folded.
//
// Outside those, runs of repeated tool calls ("Ran 6 commands", with the thinking between them) fold
// too, when enabled. They never nest: a run inside another fold shows flat when that fold opens.
import { artifactLabel } from "@/features/artifacts/kind";
import { exchangeRuns, isAskRow } from "@/features/external/exchanges";
import { fileName } from "@/lib/path";
import type { StepsCollapse, TranscriptItem } from "@/store/agents";
import { isCollapseCall } from "./collapse-call";
import { repeatRuns } from "./repeat-groups";

export { isCollapseCall } from "./collapse-call";

/** Interim prose longer than this reads as an explanation, not churn: automatic folding keeps it. */
const SHORT_TEXT_CHARS = 280;
/** A fold must hide at least this many items to be worth a line of its own. */
const MIN_FOLDED_ITEMS = 3;

export interface StepGroup {
  /** Stable while the group grows at its end; distinct from any item key. */
  key: string;
  label: string;
  /**
   * `agent`: folded by the agent, labeled with its summary. `auto`: found by Muon. `exchange`: the
   * agent talking with external agents on its own. `repeat`: adjacent calls of one kind of tool.
   */
  source: "agent" | "auto" | "exchange" | "repeat";
  items: TranscriptItem[];
  /** How many of the items are tool calls. */
  steps: number;
  /** Shown instead of the step count, e.g. "4 messages" or "211 lines". */
  count?: string;
  /** A repeat group's tool, for its icon. */
  tool?: string;
  /** A repeat group's targets, after its label: "panel.html, panel.js". */
  detail?: string;
  /** How many of a repeat group's calls failed. */
  failed?: number;
}

export type TranscriptEntry = { kind: "item"; item: TranscriptItem } | { kind: "group"; group: StepGroup };

export interface TidyOptions {
  /** Find rewritten-file runs automatically (the `chat.collapseRevisions` setting). */
  auto: boolean;
  /**
   * In a thread's transcript, where external replies show: drop the agent's `ask_external_agent`
   * rows (the reply rows say it) and fold runs of its exchanges, naming who they were with.
   */
  externalNames?: (participantId: string) => string;
  /**
   * Fold runs of repeated tool calls (the `chat.groupRepeatedTools` setting). `working`: the agent
   * is running, so the run it's still adding to stays open.
   */
  repeats?: { working: boolean };
}

/** A run of transcript indexes, `start` through `end`. */
interface Span {
  start: number;
  end: number;
  label: string;
  source: StepGroup["source"];
  count?: string;
  tool?: string;
  detail?: string;
  failed?: number;
}

/** The transcript as it shows: single items, and folded runs in their place. */
export function tidyTranscript(
  all: readonly TranscriptItem[],
  collapses: readonly StepsCollapse[],
  options: TidyOptions,
): TranscriptEntry[] {
  const names = options.externalNames;
  const items = names ? all.filter((item) => !isAskRow(item)) : all;
  const folds = mergeSpans(agentSpans(items, collapses), options.auto ? autoSpans(items) : []);
  const exchanges: Span[] = names
    ? exchangeRuns(items, names)
        .filter((run) => !folds.some((fold) => overlaps(fold, run)))
        .map((run): Span => ({ ...run, source: "exchange" }))
    : [];
  const outer = [...folds, ...exchanges].sort((a, b) => a.start - b.start);
  const spans = options.repeats ? withRepeats(items, outer, options.repeats.working) : outer;
  const entries: TranscriptEntry[] = [];
  let next = 0;
  for (const span of spans) {
    for (; next < span.start; next++) entries.push({ kind: "item", item: items[next] });
    entries.push({ kind: "group", group: toGroup(items, span) });
    next = span.end + 1;
  }
  for (; next < items.length; next++) entries.push({ kind: "item", item: items[next] });
  return entries;
}

/** The group a transcript item is folded into, if any. */
export function groupContaining(entries: readonly TranscriptEntry[], itemKey: string): StepGroup | null {
  for (const entry of entries) {
    if (entry.kind === "group" && entry.group.items.some((item) => item.key === itemKey)) return entry.group;
  }
  return null;
}

function toGroup(items: readonly TranscriptItem[], span: Span): StepGroup {
  const folded = items.slice(span.start, span.end + 1);
  return {
    key: `steps:${folded[0].key}`,
    label: span.label,
    source: span.source,
    count: span.count,
    tool: span.tool,
    detail: span.detail,
    failed: span.failed,
    items: folded,
    steps: folded.filter((item) => item.kind === "tool" && !isCollapseCall(item.call)).length,
  };
}

// ---- What may be folded ------------------------------------------------------------------------

/**
 * Whether an agent's own fold may hide `item`. Never the user's messages, anything that waits on
 * the user or still runs, questions, widgets, subagents, or turn boundaries.
 */
function agentMayHide(item: TranscriptItem): boolean {
  switch (item.kind) {
    case "tool":
      return item.result !== null && !item.call.childAgentId;
    case "permission":
      return item.decision !== null;
    case "text":
    case "thinking":
    case "notice":
    case "hook":
      return true;
    case "focus":
    case "discarded":
    case "user":
    case "question":
    case "widget":
    case "checkpoint":
    case "compacted":
    case "turnEnd":
    case "outcome":
    case "mention":
    case "external":
    case "scheduleProposal":
    case "scheduleFired":
    case "reminder":
    case "problem":
    case "memory":
    case "terminalShared":
    case "layout":
    case "mcpServerProposal":
    case "turnPaused":
    case "turnTakenOver":
    case "waitingForBudget":
    case "scheduleRunMissed":
      return false;
  }
}

/** Automatic folds are stricter: they also keep every permission card and any longer prose. */
function autoMayHide(item: TranscriptItem): boolean {
  if (item.kind === "permission") return false;
  if (item.kind === "text") return item.text.length <= SHORT_TEXT_CHARS;
  return agentMayHide(item);
}

// ---- Folds the agent asked for -----------------------------------------------------------------

/**
 * Each `collapse_steps` range, from its first call through its last plus the reasoning right after
 * it (about what it saw). A later fold that overlaps an earlier one replaces it: the agent
 * corrected itself. Ranges that would hide something they mustn't are ignored.
 */
function agentSpans(items: readonly TranscriptItem[], collapses: readonly StepsCollapse[]): Span[] {
  const callIndex = new Map<string, number>();
  items.forEach((item, i) => {
    if (item.kind === "tool") callIndex.set(item.call.id, i);
  });
  let spans: Span[] = [];
  for (const collapse of collapses) {
    const start = callIndex.get(collapse.fromCallId);
    let end = callIndex.get(collapse.toCallId);
    if (start === undefined || end === undefined || start > end) continue;
    while (items[end + 1]?.kind === "thinking") end++;
    if (!items.slice(start, end + 1).every(agentMayHide)) continue;
    const span: Span = { start, end, label: collapse.summary, source: "agent" };
    spans = [...spans.filter((s) => !overlaps(s, span)), span];
  }
  return spans.sort((a, b) => a.start - b.start);
}

// ---- Folds found automatically -----------------------------------------------------------------

/**
 * In each turn, a file rewritten several times with checks in between (screenshots, reads,
 * commands) is being iterated on. Everything from its first write up to its final one folds; the
 * final write and what follows stay. Only when the file is clearly the subject: each write reworks
 * what an earlier one wrote, no other file is written in between, and nothing there must stay.
 */
function autoSpans(items: readonly TranscriptItem[]): Span[] {
  const spans: Span[] = [];
  for (const [from, to] of turns(items)) {
    for (const [path, writes] of writesByPath(items, from, to)) {
      const span = revisionSpan(items, path, writes);
      if (span) spans.push(span);
    }
  }
  return spans.sort((a, b) => a.start - b.start);
}

/** Index ranges between the user's messages (a message sent mid-turn starts a new range). */
function turns(items: readonly TranscriptItem[]): [number, number][] {
  const ranges: [number, number][] = [];
  let from = 0;
  items.forEach((item, i) => {
    if (item.kind !== "user") return;
    if (i > from) ranges.push([from, i - 1]);
    from = i + 1;
  });
  if (from < items.length) ranges.push([from, items.length - 1]);
  return ranges;
}

/** Indexes of successful writes and edits within `from..to`, by the file they changed. */
function writesByPath(items: readonly TranscriptItem[], from: number, to: number): Map<string, number[]> {
  const byPath = new Map<string, number[]>();
  for (let i = from; i <= to; i++) {
    const path = writtenPath(items[i]);
    if (path) byPath.set(path, [...(byPath.get(path) ?? []), i]);
  }
  return byPath;
}

function writtenPath(item: TranscriptItem): string | null {
  return item.kind === "tool" && item.result?.ok && item.result.patch ? item.result.patch.path : null;
}

function revisionSpan(items: readonly TranscriptItem[], path: string, writes: number[]): Span | null {
  if (writes.length < 2) return null;
  const final = writes[writes.length - 1];
  // The final write's own permission card stays with it.
  let end = final - 1;
  while (end >= 0 && items[end].kind === "permission") end--;
  // Start after the last thing that must stay, at the first write of the file from there.
  let barrier = -1;
  for (let i = writes[0]; i <= end; i++) if (!autoMayHide(items[i])) barrier = i;
  const earlier = writes.filter((i) => i > barrier && i <= end);
  if (earlier.length === 0) return null;
  const start = earlier[0];

  if (!eachReworksAnEarlier(items, [...earlier, final])) return null;
  const folded = items.slice(start, end + 1);
  if (folded.length < MIN_FOLDED_ITEMS) return null;
  if (folded.some((item) => writtenPath(item) !== null && writtenPath(item) !== path)) return null;
  const checked = folded.some((item) => item.kind === "tool" && writtenPath(item) === null);
  if (!checked) return null;
  return { start, end, label: `Revised ${fileName(artifactLabel(path))} ${earlier.length + 1} times`, source: "auto" };
}

/**
 * Whether every write after the first replaces text an earlier one wrote, rather than changing
 * another part of the file (several separate edits are work, not iteration). A whole-file rewrite
 * always does: what it replaces is the previous version.
 */
function eachReworksAnEarlier(items: readonly TranscriptItem[], writes: number[]): boolean {
  const written = new Set<string>();
  return writes.every((i, n) => {
    const item = items[i];
    const patch = item.kind === "tool" ? item.result?.patch : null;
    if (!patch) return false;
    const reworks = n === 0 || meaningfulLines(patch.before).some((line) => written.has(line));
    meaningfulLines(patch.after).forEach((line) => written.add(line));
    return reworks;
  });
}

/** Trimmed lines with some letters or digits: lone braces and blank lines match too easily. */
function meaningfulLines(text: string): string[] {
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length >= 3 && /[\p{L}\p{N}]/u.test(line));
}

// ---- Repeated calls ----------------------------------------------------------------------------

/** `spans` (sorted, apart) plus the runs of repeated calls in the gaps between them. */
function withRepeats(items: readonly TranscriptItem[], spans: Span[], working: boolean): Span[] {
  const gaps: [number, number][] = [];
  let next = 0;
  for (const span of spans) {
    if (span.start > next) gaps.push([next, span.start - 1]);
    next = span.end + 1;
  }
  if (next < items.length) gaps.push([next, items.length - 1]);
  const repeats = gaps.flatMap(([from, to]) =>
    repeatRuns(items, from, to, working).map((run): Span => ({ ...run, source: "repeat" })),
  );
  return [...spans, ...repeats].sort((a, b) => a.start - b.start);
}

// ---- Merging -----------------------------------------------------------------------------------

function overlaps(a: Pick<Span, "start" | "end">, b: Pick<Span, "start" | "end">): boolean {
  return a.start <= b.end && b.start <= a.end;
}

/**
 * The agent's folds, widened by any automatic fold they overlap (keeping the agent's summary),
 * plus the automatic folds that touch none of them. Both inputs are sorted and non-overlapping.
 */
function mergeSpans(agent: Span[], auto: Span[]): Span[] {
  const merged = agent.map((span) => {
    const touching = auto.filter((a) => overlaps(a, span));
    return touching.reduce(
      (wide, a) => ({ ...wide, start: Math.min(wide.start, a.start), end: Math.max(wide.end, a.end) }),
      span,
    );
  });
  const alone = auto.filter((a) => !agent.some((span) => overlaps(a, span)));
  // Widening can make two agent folds meet: they become one line, labeled by the later.
  const sorted = [...merged, ...alone].sort((a, b) => a.start - b.start);
  return sorted.reduce<Span[]>((out, span) => {
    const last = out.at(-1);
    if (!last || !overlaps(last, span)) return [...out, span];
    return [...out.slice(0, -1), { ...span, start: last.start, end: Math.max(last.end, span.end) }];
  }, []);
}
