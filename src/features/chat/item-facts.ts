// What each transcript row needs to know about the rest of the transcript, as plain values. Rows
// are memoized on these, so a streamed delta re-renders only the rows whose facts changed. Pure.
import { failedNoticeKey } from "@/store/retries";
import { resumableNoticeKey } from "@/store/interruptions";
import { isActive, type AgentState, type TranscriptItem } from "@/store/agents";
import { subagentRuns } from "@/features/agents/steps";
import { finalAnswers } from "./final-answer";

type UserItem = Extract<TranscriptItem, { kind: "user" }>;

/** Read once per render of the transcript, then looked up per row. */
export interface TranscriptFacts {
  status: AgentState["status"];
  lastKey: string | undefined;
  pendingPermissionId: string | null;
  pendingQuestionId: string | null;
  failedNoticeKey: string | null;
  resumableNoticeKey: string | null;
  /** Turns that ended in a checkpoint, which a fork can start from. */
  checkpointTurns: ReadonlySet<number>;
  /** Each turn's answering prose, by item key, with the message it answers. */
  answers: ReadonlyMap<string, UserItem | null>;
  /** For each subagent call, which run of that subagent it started (1 for the spawn). */
  subagentRuns: ReadonlyMap<string, number>;
}

/** One row's facts. Every field is a primitive or an item from the transcript, so rows compare cheaply. */
export interface ItemFacts {
  /** A user message: a checkpoint ended the turn before it, so the thread can branch here. */
  canBranch: boolean;
  /** Prose that answers its turn, and the message it answers. */
  isAnswer: boolean;
  question: UserItem | null;
  /** Thinking still being written. */
  live: boolean;
  /** A subagent call: which run of the subagent it started. */
  run: number;
  /** A permission or question the agent is waiting on. */
  pending: boolean;
  /** A retry notice still counting down: when the step is tried again. */
  retryAt: number | undefined;
  /** The notice a failed turn ended with, where Retry goes. */
  canRetry: boolean;
  /** The notice a turn cut off by Muon closing ended with, where Resume goes. */
  canResume: boolean;
}

const NO_FACTS: ItemFacts = {
  canBranch: false,
  isAnswer: false,
  question: null,
  live: false,
  run: 0,
  pending: false,
  retryAt: undefined,
  canRetry: false,
  canResume: false,
};

export function transcriptFacts(agent: AgentState): TranscriptFacts {
  return {
    status: agent.status,
    lastKey: agent.transcript.at(-1)?.key,
    pendingPermissionId: agent.pendingPermission?.id ?? null,
    pendingQuestionId: agent.pendingQuestion?.id ?? null,
    failedNoticeKey: failedNoticeKey(agent),
    resumableNoticeKey: resumableNoticeKey(agent),
    checkpointTurns: new Set(agent.transcript.flatMap((i) => (i.kind === "checkpoint" ? [i.turn] : []))),
    answers: finalAnswers(agent.transcript),
    subagentRuns: subagentRuns(agent),
  };
}

export function itemFacts(item: TranscriptItem, facts: TranscriptFacts): ItemFacts {
  switch (item.kind) {
    case "user":
      // Branching before turn N restores the checkpoint that ended turn N−1.
      return facts.checkpointTurns.has(item.turn - 1) ? { ...NO_FACTS, canBranch: true } : NO_FACTS;
    case "text":
      return facts.answers.has(item.key) ? { ...NO_FACTS, isAnswer: true, question: facts.answers.get(item.key) ?? null } : NO_FACTS;
    case "thinking":
      return facts.status === "thinking" && item.key === facts.lastKey ? { ...NO_FACTS, live: true } : NO_FACTS;
    case "tool":
      return item.call.childAgentId ? { ...NO_FACTS, run: facts.subagentRuns.get(item.key) ?? 0 } : NO_FACTS;
    case "permission":
      return facts.pendingPermissionId === item.request.id ? { ...NO_FACTS, pending: true } : NO_FACTS;
    case "question":
      return facts.pendingQuestionId === item.request.id ? { ...NO_FACTS, pending: true } : NO_FACTS;
    case "notice": {
      // Counts down only while the step is still waiting on it.
      const counting = item.retryAt !== undefined && isActive(facts.status) && item.key === facts.lastKey;
      return {
        ...NO_FACTS,
        retryAt: counting ? item.retryAt : undefined,
        canRetry: item.key === facts.failedNoticeKey,
        canResume: item.key === facts.resumableNoticeKey,
      };
    }
    default:
      return NO_FACTS;
  }
}
