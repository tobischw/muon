// Exchanges the thread's agent started with `ask_external_agent` (docs/external-agents.md §9), for
// the transcript: the call's own row is redundant beside the reply row, and a run of exchanges folds
// into one line, "Agent ↔ Mika · 4 messages". Pure.
import type { TranscriptItem } from "@/store/agents";

export const ASK_EXTERNAL_TOOL = "ask_external_agent";

/** Interim prose longer than this between exchanges is an explanation, and ends a run. */
const SHORT_TEXT_CHARS = 280;
/** A run folds once it holds this many exchanges. */
const MIN_EXCHANGES = 2;

/**
 * A call to `ask_external_agent` that didn't fail: its reply row (and card) show it. A failed one
 * stays, since nothing else says why.
 */
export function isAskRow(item: TranscriptItem): boolean {
  return item.kind === "tool" && item.call.name === ASK_EXTERNAL_TOOL && (item.result === null || item.result.ok);
}

/** "Asked by the agent", or by the named subagent. */
export function askedByLabel(subagentTitle: string | null): string {
  return subagentTitle ? `Asked by ${subagentTitle}` : "Asked by the agent";
}

export interface ExchangeRun {
  start: number;
  end: number;
  label: string;
  /** "4 messages": each exchange is a question and a reply. */
  count: string;
}

/** Runs of finished agent-started exchanges, with only short prose and answered cards between. */
export function exchangeRuns(items: readonly TranscriptItem[], nameOf: (participantId: string) => string): ExchangeRun[] {
  const runs: ExchangeRun[] = [];
  let start = -1;
  let end = -1;
  let exchanges = 0;
  let names: string[] = [];
  const flush = () => {
    if (exchanges >= MIN_EXCHANGES) {
      runs.push({ start, end, label: `Agent ↔ ${names.join(", ")}`, count: `${exchanges * 2} messages` });
    }
    start = -1;
    end = -1;
    exchanges = 0;
    names = [];
  };
  items.forEach((item, i) => {
    if (isFinishedExchange(item)) {
      if (start < 0) start = i;
      end = i;
      exchanges++;
      const name = nameOf(item.participantId);
      if (!names.includes(name)) names.push(name);
    } else if (mayJoin(item)) {
      if (start < 0) start = i;
    } else {
      flush();
    }
  });
  flush();
  return runs;
}

function isFinishedExchange(item: TranscriptItem): item is Extract<TranscriptItem, { kind: "external" }> {
  return (
    item.kind === "external" &&
    item.question !== undefined &&
    item.status !== "replying" &&
    item.fileRequests.every((r) => r.decision !== null)
  );
}

/** What may sit inside a run without breaking it. */
function mayJoin(item: TranscriptItem): boolean {
  switch (item.kind) {
    case "thinking":
      return true;
    case "text":
      return item.text.length <= SHORT_TEXT_CHARS;
    case "permission":
      return item.request.externalAsk !== undefined && item.decision !== null;
    case "tool":
      return isAskRow(item) && item.result !== null;
    default:
      return false;
  }
}
