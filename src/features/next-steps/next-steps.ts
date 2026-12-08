// Which next steps a finished thread offers under its last reply, and what picking one does. App
// actions come from state (no model call); follow-up requests from `nextStepsSuggested`. Pure.
import type { CommandContribution, ProcessInfo } from "@/lib/protocol";
import { commandPhrase } from "@/features/chat/items/command-phrase";
import { commandOf } from "@/features/chat/items/tool-title";
import { finishedTurn, type AgentState, type TranscriptItem } from "@/store/agents";

/** More than this reads as a menu, not a hint. */
export const MAX_STEPS = 3;

/** `threads.suggestNextSteps`: off, only app actions show (the engine makes no call either). */
export const SUGGEST_KEY = "threads.suggestNextSteps";

/** The PR helper's Open PR (`muon.pr-helper`), offered while that extension is on. */
export const OPEN_PR_COMMAND = "muon.pr-helper.openPr";

export type NextStep =
  | { kind: "review"; label: string }
  | { kind: "preview"; label: string; port: number }
  | { kind: "command"; label: string; command: CommandContribution }
  /** A request for the agent, put in the composer (or sent). */
  | { kind: "prompt"; label: string; text: string };

/** What besides the thread decides its steps. */
export interface StepFacts {
  /** Unsent text in the thread's composer: typing hides the row. */
  draft: string;
  /** The turn whose row the user cleared by picking a step. */
  cleared: number | undefined;
  /** The merge bar above the composer offers Review changes itself. */
  mergeBarReviews: boolean;
  /** All known processes; the thread's are picked out. */
  processes: readonly ProcessInfo[];
  /** The PR helper's Open PR, while it's on. */
  openPr: CommandContribution | null;
  /** `threads.suggestNextSteps`. */
  suggest: boolean;
}

/**
 * The steps to offer, at most [`MAX_STEPS`]: only for a thread whose turn just finished and that waits
 * for the user, with nothing typed. A live preview first, then the changes, the suggested requests,
 * Open PR and Run tests.
 */
export function nextSteps(agent: AgentState, facts: StepFacts): NextStep[] {
  const turn = finishedTurn(agent);
  if (turn === null || facts.cleared === turn || facts.draft.trim() !== "") return [];
  if (agent.pendingQuestion || agent.pendingPermission || agent.queued.length > 0) return [];
  const items = turnItems(agent.transcript, turn);
  const merge = agent.merge;
  const suggested = agent.nextSteps?.turn === turn ? agent.nextSteps : null;
  const steps: NextStep[] = [];

  const port = previewPort(agent, items, facts.processes);
  if (port !== null) steps.push({ kind: "preview", label: "Open preview", port });
  const unmerged = merge !== null && (merge.ahead > 0 || merge.uncommitted);
  if (unmerged && !facts.mergeBarReviews) steps.push({ kind: "review", label: "Review changes" });
  if (suggested && facts.suggest) {
    for (const text of suggested.prompts) steps.push({ kind: "prompt", label: text, text });
  }
  if (facts.openPr && merge !== null && merge.ahead > 0) steps.push({ kind: "command", label: "Open PR", command: facts.openPr });
  const tests = suggested?.testCommand;
  if (tests && editedWithoutTests(items, tests)) {
    steps.push({ kind: "prompt", label: "Run tests", text: `Run the tests with \`${tests}\` and fix anything that fails.` });
  }
  return steps.slice(0, MAX_STEPS);
}

/** What picking a step does: a request fills the composer, or with ⌘ sends at once; the rest run. */
export type StepEffect = { kind: "fill"; text: string } | { kind: "send"; text: string } | { kind: "run" };

export function pickEffect(step: NextStep, send: boolean): StepEffect {
  if (step.kind !== "prompt") return { kind: "run" };
  return { kind: send ? "send" : "fill", text: step.text };
}

/** The items of turn `turn`: from its first message on. */
function turnItems(transcript: readonly TranscriptItem[], turn: number): readonly TranscriptItem[] {
  const start = transcript.findIndex((item) => item.kind === "user" && item.turn === turn);
  return start < 0 ? [] : transcript.slice(start);
}

/** A port a server this turn started still listens on. */
function previewPort(agent: AgentState, items: readonly TranscriptItem[], processes: readonly ProcessInfo[]): number | null {
  const since = items[0]?.at;
  if (since === undefined) return null;
  const server = processes.find(
    (p) => p.threadId === agent.info.rootId && !p.terminal && p.status.state === "running" && p.ports.length > 0 && p.startedAt >= since,
  );
  return server?.ports[0] ?? null;
}

const EDIT_TOOLS = new Set(["edit_file", "write_file"]);

/** The turn changed project files (not artifacts) and ran no tests. */
function editedWithoutTests(items: readonly TranscriptItem[], testCommand: string): boolean {
  let edited = false;
  for (const item of items) {
    if (item.kind !== "tool") continue;
    const path = item.result?.patch?.path;
    if (EDIT_TOOLS.has(item.call.name) && path && !path.startsWith("artifact:")) edited = true;
    const command = commandOf(item.call);
    if (command !== null && (command.includes(testCommand) || /\brun tests\b/i.test(commandPhrase(command)))) return false;
  }
  return edited;
}
