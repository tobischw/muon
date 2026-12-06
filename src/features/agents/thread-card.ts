// The text of a thread's hover card, from its stats: a header line, four key numbers, then a short
// list. Anything zero or unknown is left out, so a fresh thread's card stays small. Pure.
import { percentLabel } from "@/features/chat/context-meter";
import { formatUsd } from "@/features/providers/limits";
import { formatRelative, formatTokens } from "@/lib/format";
import { formatDuration } from "./format";
import type { ThreadStats } from "./thread-stats";

/** One of the key numbers. `alert` shows in the failure color, before `note`. */
export interface CardFigure {
  label: string;
  value: string;
  alert?: string;
  note?: string;
}

/** A line of the list: a muted label and one or more values. `alert` follows the first, in the failure color. */
export interface CardRow {
  label: string;
  values: string[];
  alert?: string;
}

/** How many tool kinds the list names; the rest add up as "N other". */
const TOP_KINDS = 3;

/** "Started 2h ago", and when it last did anything once it has stopped. */
export function cardSubtitle(stats: ThreadStats, now: number): string {
  const started = `Started ${formatRelative(stats.startedAt, now)}`;
  return stats.lastActivityAt === null ? started : `${started} · last active ${formatRelative(stats.lastActivityAt, now)}`;
}

export function cardFigures(stats: ThreadStats): CardFigure[] {
  const figures: CardFigure[] = [];
  if (stats.activeMs >= 1000) figures.push({ label: "Active", value: formatDuration(stats.activeMs) });
  if (stats.costUsd !== null) figures.push({ label: "Cost", value: formatCost(stats.costUsd) });
  if (stats.tokens.total > 0) figures.push({ label: "Tokens", value: formatTokens(stats.tokens.total) });
  const { total, failed, successRate } = stats.tools;
  if (total > 0) {
    figures.push({
      label: "Tool calls",
      value: String(total),
      ...(failed > 0 && { alert: `${failed} failed` }),
      ...(successRate !== null && successRate < 1 && { note: `${percentLabel(successRate)} ok` }),
    });
  }
  return figures;
}

export function cardRows(stats: ThreadStats): CardRow[] {
  const rows: CardRow[] = [];
  const messages = joined([counted(stats.messages.sent, "sent"), counted(stats.messages.replies, "replies", "reply")]);
  if (messages) rows.push({ label: "Messages", values: [messages] });

  const { kinds } = stats.tools;
  if (kinds.length > 0) {
    // A kind and its count stay on one line when the row wraps.
    const named = kinds.slice(0, TOP_KINDS).map((k) => `${k.label}\u00a0${k.count}`);
    const other = kinds.slice(TOP_KINDS).reduce((n, k) => n + k.count, 0);
    rows.push({ label: "Tools", values: [joined([...named, other > 0 ? `${other} other` : null])!] });
  }

  const { subagents } = stats;
  if (subagents.total > 0) {
    rows.push({
      label: "Subagents",
      values: [joined([String(subagents.total), counted(subagents.running, "running")])!],
      ...(subagents.failed > 0 && { alert: `${subagents.failed} failed` }),
    });
  }

  const { tokens } = stats;
  if (tokens.total > 0) {
    const parts = [`${formatTokens(tokens.input)} in`, `${formatTokens(tokens.output)} out`, tokens.cached > 0 ? `${formatTokens(tokens.cached)} cached` : null];
    rows.push({ label: "Tokens", values: [joined(parts)!] });
  }

  const { context } = stats;
  if (context && context.used > 0) {
    const value = context.fraction !== null && context.window !== null ? `${percentLabel(context.fraction)} of ${formatTokens(context.window)}` : formatTokens(context.used);
    rows.push({ label: "Context", values: [value] });
  }

  const files = joined([counted(stats.filesChanged, "changed"), counted(stats.checkpoints, "checkpoints", "checkpoint")]);
  if (files) rows.push({ label: "Files", values: [files] });

  // One model is named; several each say what they cost, since that's why they're listed.
  if (stats.models.length === 1) rows.push({ label: "Model", values: [stats.models[0].label] });
  if (stats.models.length > 1) {
    rows.push({ label: "Models", values: stats.models.map((m) => (m.usd === null ? m.label : `${m.label} · ${formatCost(m.usd)}`)) });
  }
  return rows;
}

/** "$1.24"; "<$0.01" for a cost that would round to nothing. */
export function formatCost(usd: number): string {
  return usd > 0 && usd < 0.005 ? "<$0.01" : formatUsd(usd);
}

/** "4 sent"; null for none. */
function counted(n: number, plural: string, singular = plural): string | null {
  return n > 0 ? `${n} ${n === 1 ? singular : plural}` : null;
}

function joined(parts: (string | null)[]): string | null {
  const kept = parts.filter((p): p is string => p !== null);
  return kept.length > 0 ? kept.join(" · ") : null;
}
