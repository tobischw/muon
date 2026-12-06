// The numbers behind a thread's hover card: messages, time, tool calls, subagents, tokens and cost.
// A thread's subagents roll up into it (their work is its work); forks don't, they're threads of
// their own with their own card. Pure. Each transcript is tallied once and remembered by identity,
// so reopening the card, or a usage update while it's open, doesn't walk unchanged transcripts.
import { costUsd, pricingOf } from "@/features/extensions/host/agent-summary";
import { readContext } from "@/features/chat/context-meter";
import { isAskUserCall } from "@/features/chat/items/questions";
import { isCollapseCall } from "@/features/chat/tidy/collapse-call";
import { findModel } from "@/features/providers/model";
import { TASKS_TOOL } from "@/features/tasks/tasks";
import { isArtifactPath, type AgentId, type ModelInfo, type ToolCall } from "@/lib/protocol";
import { activeDuration, isActive, type AgentState, type TranscriptItem } from "@/store/agents";

export interface ToolKind {
  /** Plural, the way the transcript names it: "Commands", "Reads". */
  label: string;
  count: number;
}

export interface ModelCost {
  model: string;
  label: string;
  tokens: number;
  /** Null when the model's price is unknown. */
  usd: number | null;
}

export interface ThreadStats {
  startedAt: number;
  /** When anything in the thread last happened; null while it's running (that's now). */
  lastActivityAt: number | null;
  /** The thread's own working time; its subagents run inside it. */
  activeMs: number;
  messages: { sent: number; replies: number };
  tools: { total: number; failed: number; /** 0 to 1; null before any call finished. */ successRate: number | null; kinds: ToolKind[] };
  subagents: { total: number; running: number; failed: number };
  /** `input` is uncached prompt (fresh and cache writes); `cached` is read from the cache. */
  tokens: { input: number; output: number; cached: number; total: number };
  /** Total of the models with a known price; null when none has one. */
  costUsd: number | null;
  /** Most expensive first. */
  models: ModelCost[];
  context: { used: number; window: number | null; fraction: number | null } | null;
  filesChanged: number;
  checkpoints: number;
}

/** What one transcript contributes; remembered per transcript array. */
interface Tally {
  sent: number;
  replies: number;
  calls: number;
  finished: number;
  failed: number;
  kinds: Map<string, number>;
  files: Set<string>;
  checkpoints: number;
  lastAt: number | null;
}

const tallies = new WeakMap<readonly TranscriptItem[], Tally>();

/** The stats of thread `rootId` and the subagents under it, at `now`. Null when it's gone. */
export function threadStats(
  agents: Readonly<Record<AgentId, AgentState>>,
  rootId: AgentId,
  models: readonly ModelInfo[],
  now: number,
): ThreadStats | null {
  const thread = agents[rootId];
  if (!thread) return null;
  const subagents = subagentsOf(agents, thread);
  const all = [thread, ...subagents];
  const tallied = all.map((agent) => tallyOf(agent.transcript));
  const own = tallied[0];

  const kinds = new Map<string, number>();
  const files = new Set<string>();
  for (const tally of tallied) {
    tally.kinds.forEach((count, label) => kinds.set(label, (kinds.get(label) ?? 0) + count));
    tally.files.forEach((path) => files.add(path));
  }
  const calls = sum(tallied, (t) => t.calls);
  const finished = sum(tallied, (t) => t.finished);
  const failed = sum(tallied, (t) => t.failed);
  const lastAts = tallied.flatMap((t) => (t.lastAt === null ? [] : [t.lastAt]));
  const modelCosts = costsByModel(all, models);
  const priced = modelCosts.filter((m) => m.usd !== null);

  return {
    startedAt: thread.startedAt,
    lastActivityAt: all.some((a) => isActive(a.status)) ? null : Math.max(thread.endedAt ?? thread.startedAt, ...lastAts),
    activeMs: activeDuration(thread, now),
    messages: { sent: own.sent, replies: own.replies },
    tools: {
      total: calls,
      failed,
      successRate: finished === 0 ? null : (finished - failed) / finished,
      kinds: [...kinds].map(([label, count]) => ({ label, count })).sort((a, b) => b.count - a.count),
    },
    subagents: {
      total: subagents.length,
      running: subagents.filter((a) => isActive(a.status)).length,
      failed: subagents.filter((a) => a.status === "failed").length,
    },
    tokens: tokensOf(all),
    costUsd: priced.length === 0 ? null : sum(priced, (m) => m.usd ?? 0),
    models: modelCosts,
    context: contextOf(thread),
    filesChanged: files.size,
    checkpoints: own.checkpoints,
  };
}

/** Its subagents and theirs, but not forks (or what runs under them). */
function subagentsOf(agents: Readonly<Record<AgentId, AgentState>>, parent: AgentState): AgentState[] {
  return parent.children.flatMap((id) => {
    const child = agents[id];
    return child?.info.kind === "subagent" ? [child, ...subagentsOf(agents, child)] : [];
  });
}

function tallyOf(transcript: readonly TranscriptItem[]): Tally {
  const known = tallies.get(transcript);
  if (known) return known;
  const tally: Tally = { sent: 0, replies: 0, calls: 0, finished: 0, failed: 0, kinds: new Map(), files: new Set(), checkpoints: 0, lastAt: null };
  for (const item of transcript) {
    tally.lastAt = item.at;
    switch (item.kind) {
      case "user":
        tally.sent++;
        break;
      case "text":
        tally.replies++;
        break;
      case "checkpoint":
        tally.checkpoints++;
        break;
      case "tool": {
        const label = toolKind(item.call);
        if (!label) break;
        tally.calls++;
        tally.kinds.set(label, (tally.kinds.get(label) ?? 0) + 1);
        if (!item.result) break;
        tally.finished++;
        if (!item.result.ok) tally.failed++;
        const path = item.result.ok ? item.result.patch?.path : undefined;
        if (path && !isArtifactPath(path)) tally.files.add(path);
        break;
      }
    }
  }
  tallies.set(transcript, tally);
  return tally;
}

const KIND_LABEL: Readonly<Record<string, string>> = {
  read_file: "Reads",
  glob: "Searches",
  grep: "Searches",
  bash: "Commands",
  edit_file: "Edits",
  write_file: "Writes",
  web_search: "Web searches",
  web_fetch: "Fetches",
  skill: "Skills",
};

/**
 * The kind a call counts under, or null for calls that aren't work of their own: the task list and
 * step folds are bookkeeping, and subagents have their own line.
 */
function toolKind(call: ToolCall): string | null {
  if (call.childAgentId || call.name === TASKS_TOOL || isCollapseCall(call)) return null;
  if (isAskUserCall(call)) return "Questions";
  return KIND_LABEL[call.name] ?? humanize(call.name);
}

/** "mcp__github__create_issue" → "Create issue". */
function humanize(name: string): string {
  const words = (name.split("__").pop() ?? name).replace(/_/g, " ").trim();
  return words ? words[0].toUpperCase() + words.slice(1) : name;
}

function tokensOf(agents: readonly AgentState[]): ThreadStats["tokens"] {
  const input = sum(agents, (a) => a.usage.inputTokens + a.usage.cacheWriteTokens);
  const output = sum(agents, (a) => a.usage.outputTokens);
  const cached = sum(agents, (a) => a.usage.cacheReadTokens);
  return { input, output, cached, total: input + output + cached };
}

/** Each agent's usage at the model it runs on, added up per model. */
function costsByModel(agents: readonly AgentState[], models: readonly ModelInfo[]): ModelCost[] {
  const byModel = new Map<string, ModelCost>();
  for (const agent of agents) {
    const { usage } = agent;
    const model = agent.info.options.model;
    const tokens = usage.inputTokens + usage.outputTokens + usage.cacheReadTokens + usage.cacheWriteTokens;
    if (tokens === 0) continue;
    const pricing = pricingOf(models, model);
    const usd = pricing ? costUsd(usage, pricing) : null;
    const seen = byModel.get(model);
    if (seen) {
      seen.tokens += tokens;
      if (usd !== null) seen.usd = (seen.usd ?? 0) + usd;
    } else {
      byModel.set(model, { model, label: findModel(models, model)?.label ?? bareId(model), tokens, usd });
    }
  }
  return [...byModel.values()].sort((a, b) => (b.usd ?? 0) - (a.usd ?? 0) || b.tokens - a.tokens);
}

function bareId(model: string): string {
  return model.slice(model.indexOf(":") + 1);
}

function contextOf(thread: AgentState): ThreadStats["context"] {
  if (!thread.context) return null;
  const { used, fraction } = readContext(thread.context);
  return { used, window: thread.context.contextWindow, fraction };
}

function sum<T>(items: readonly T[], of: (item: T) => number): number {
  return items.reduce((total, item) => total + of(item), 0);
}
