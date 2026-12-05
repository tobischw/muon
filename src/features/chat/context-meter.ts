// How full an agent's context is, as numbers and the plain text the meter and its hover card show. Pure.
import { formatTokens } from "@/lib/format";
import { DEFAULT_PROVIDER_ID } from "@/features/providers/model";
import { remainingNow } from "@/features/providers/limits";
import type { ContextUsage, RateLimit } from "@/lib/protocol";

/** `near`: close to or past where compaction happens. `full`: close to the end of the window. */
export type ContextLevel = "normal" | "near" | "full";

/** "Close" means within this share of the mark. */
const CLOSE = 0.1;

export interface ContextReading {
  /** The prompt's size now. */
  used: number;
  /** Share of the window used, 0 to 1; null when the window is unknown. */
  fraction: number | null;
  /** Tokens until compaction; 0 once past it. */
  untilCompaction: number;
  /** Tokens until the window is full; null when the window is unknown. */
  untilFull: number | null;
  level: ContextLevel;
}

export function readContext(context: ContextUsage): ContextReading {
  const used = context.promptTokens;
  const window = context.contextWindow !== null && context.contextWindow > 0 ? context.contextWindow : null;
  return {
    used,
    fraction: window === null ? null : clamp(used / window),
    untilCompaction: Math.max(0, context.compactAt - used),
    untilFull: window === null ? null : Math.max(0, window - used),
    level: contextLevel(used, context.compactAt, window),
  };
}

function contextLevel(used: number, compactAt: number, window: number | null): ContextLevel {
  if (window !== null && used >= window * (1 - CLOSE)) return "full";
  if (compactAt > 0 && used >= compactAt * (1 - CLOSE)) return "near";
  return "normal";
}

function clamp(fraction: number): number {
  return Math.min(1, Math.max(0, fraction));
}

/** 0.623 → "62%". */
export function percentLabel(fraction: number): string {
  return `${Math.round(clamp(fraction) * 100)}%`;
}

/** The hover card: size against the window, compaction, cache, this turn's output, then rate limits. */
export function contextLines(context: ContextUsage, rateLimits: readonly RateLimit[] = [], now = 0): string[] {
  const reading = readContext(context);
  const used = formatTokens(reading.used);
  const compactAt = formatTokens(context.compactAt);
  const lines: string[] = [];

  if (context.contextWindow !== null && reading.untilFull !== null) {
    lines.push(`${used} of ${formatTokens(context.contextWindow)} tokens · ${formatTokens(reading.untilFull)} left`);
    lines.push(
      reading.untilCompaction > 0
        ? `Compacts at ${compactAt} (${formatTokens(reading.untilCompaction)} away)`
        : `Compacts at ${compactAt} (reached)`,
    );
  } else {
    lines.push(`${used} tokens · compacts at ${compactAt}`);
  }

  if (context.cachedTokens > 0 && context.promptTokens > 0) {
    lines.push(`Cached: ${percentLabel(context.cachedTokens / context.promptTokens)} of the last request`);
  }
  if (context.turnOutputTokens > 0) lines.push(`Output this turn: ${formatTokens(context.turnOutputTokens)}`);

  for (const limit of rateLimits) {
    const line = rateLimitLine(limit, now);
    if (line) lines.push(line);
  }
  return lines;
}

/** "Requests: 3,940 left"; null when the provider didn't say what's left. */
export function rateLimitLine(limit: RateLimit, now: number): string | null {
  const remaining = remainingNow(limit, now);
  return remaining === null ? null : `${limit.name}: ${formatCount(remaining)} left`;
}

/** Exact below 10,000, where "4.0k" would hide that requests are running out; then "380k", "1.9M". */
function formatCount(n: number): string {
  return n < 10_000 ? n.toLocaleString("en-US") : formatTokens(n);
}

/** For a thread row's dot: "Context 91% full · compacts soon"; null when there's nothing to flag. */
export function contextWarning(context: ContextUsage): string | null {
  const reading = readContext(context);
  if (reading.level === "normal") return null;
  const size = reading.fraction === null ? `at ${formatTokens(reading.used)} tokens` : `${percentLabel(reading.fraction)} full`;
  return `Context ${size} · compacts soon`;
}

/** The provider a `provider:model` id belongs to; bare ids predate providers and are Anthropic's. */
export function providerOf(model: string): string {
  const colon = model.indexOf(":");
  return colon === -1 ? DEFAULT_PROVIDER_ID : model.slice(0, colon);
}
