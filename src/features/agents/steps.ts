// Summaries of what agents did, for cards, headers and progress lines.
import type { AgentId, Outcome } from "@/lib/protocol";
import { activeDuration, isActive, type AgentNode, type AgentState, type TranscriptItem } from "@/store/agents";

export interface Step {
  key: string;
  title: string;
  summary: string;
  ok: boolean;
}

/** The last `count` finished tool calls, oldest first. */
export function recentSteps(agent: AgentState, count: number): Step[] {
  const steps: Step[] = [];
  for (let i = agent.transcript.length - 1; i >= 0 && steps.length < count; i--) {
    const item = agent.transcript[i];
    if (item.kind === "tool" && item.result) {
      steps.unshift({ key: item.key, title: item.call.title, summary: item.result.summary, ok: item.result.ok });
    }
  }
  return steps;
}

export function toolCallCount(agent: AgentState): number {
  return agent.transcript.filter((item) => item.kind === "tool").length;
}

export function totalTokens(agent: AgentState): number {
  return agent.usage.inputTokens + agent.usage.outputTokens;
}

/** What a finished agent reported: its outcome summary, else its last message. */
export function reportOf(agent: AgentState): string | null {
  return outcomeReport(agent.outcome) ?? lastText(agent.transcript);
}

/**
 * Which run of a subagent the parent's call `callKey` started: 1 for the spawn,
 * 2 and up when the parent resumed it.
 */
export function subagentRun(parent: AgentState, childId: AgentId, callKey: string): number {
  let run = 0;
  for (const item of parent.transcript) {
    if (item.kind === "tool" && item.call.childAgentId === childId) run++;
    if (item.key === callKey) break;
  }
  return run;
}

export interface RunEnd {
  outcome: Outcome;
  report: string | null;
  /** The subagent was resumed since. */
  superseded: boolean;
}

/** How the `run`th run of a subagent ended, or null while it hasn't. */
export function runEnd(agent: AgentState, run: number): RunEnd | null {
  let start = 0;
  let seen = 0;
  for (let i = 0; i < agent.transcript.length; i++) {
    const item = agent.transcript[i];
    if (item.kind !== "outcome") continue;
    if (++seen === run) {
      return {
        outcome: item.outcome,
        report: outcomeReport(item.outcome) ?? lastText(agent.transcript.slice(start, i)),
        superseded: agent.transcript.slice(i + 1).some((later) => later.kind === "user"),
      };
    }
    start = i + 1;
  }
  return null;
}

function outcomeReport(outcome: Outcome | null): string | null {
  if (outcome?.kind === "done" && outcome.summary.trim()) return outcome.summary.trim();
  if (outcome?.kind === "failed") return outcome.error;
  return null;
}

function lastText(items: readonly TranscriptItem[]): string | null {
  for (let i = items.length - 1; i >= 0; i--) {
    const item = items[i];
    if (item.kind === "text" && item.text.trim()) return item.text.trim();
  }
  return null;
}

export interface TreeStats {
  agents: number;
  running: number;
  toolCalls: number;
  /** Active time of the root agent. */
  activeMs: number;
  tokens: number;
}

/** Totals over an agent and everything it spawned. */
export function treeStats(nodes: AgentNode[], now: number): TreeStats {
  return {
    agents: nodes.length,
    running: nodes.filter((n) => isActive(n.agent.status)).length,
    toolCalls: nodes.reduce((sum, n) => sum + toolCallCount(n.agent), 0),
    activeMs: nodes[0] ? activeDuration(nodes[0].agent, now) : 0,
    tokens: nodes.reduce((sum, n) => sum + totalTokens(n.agent), 0),
  };
}

/** The transcript item in the parent where a subagent was started. */
export function spawnItemKey(parent: AgentState, childId: string): string | null {
  const item = parent.transcript.find((i) => i.kind === "tool" && i.call.childAgentId === childId);
  return item?.key ?? null;
}

/**
 * Share of prompt tokens read from the prompt cache across `nodes`, 0–1, or null before
 * anything was sent. Cache reads cost about a tenth of normal input.
 */
export function cacheShare(nodes: AgentNode[]): number | null {
  let read = 0;
  let total = 0;
  for (const { agent } of nodes) {
    const { inputTokens, cacheReadTokens, cacheWriteTokens } = agent.usage;
    read += cacheReadTokens;
    total += inputTokens + cacheReadTokens + cacheWriteTokens;
  }
  return total > 0 ? read / total : null;
}
