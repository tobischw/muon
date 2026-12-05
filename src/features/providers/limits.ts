// Pure text for what a provider said about the room that is left: credit and rate limits.
import type { Balance, ProviderLimits, RateLimit } from "@/lib/protocol";
import { formatDuration } from "@/features/agents/format";
import { formatTokens } from "@/lib/format";

/** 14.5 → "$14.50". */
export function formatUsd(amount: number): string {
  return `$${amount.toFixed(2)}`;
}

/** "$14.50 left of $20.00", "$14.50 left" or "$5.50 used"; null when the provider says nothing. */
export function balanceText(balance: Balance): string | null {
  if (balance.remaining !== null) {
    const left = `${formatUsd(balance.remaining)} left`;
    return balance.limit !== null ? `${left} of ${formatUsd(balance.limit)}` : left;
  }
  if (balance.used !== null) return `${formatUsd(balance.used)} used`;
  return null;
}

/** What is left now. Once the reset time has passed, the limit is full again. */
export function remainingNow(limit: RateLimit, now: number): number | null {
  if (limit.limit !== null && limit.resetsAt !== null && limit.resetsAt <= now) return limit.limit;
  return limit.remaining;
}

/** Exact below 10,000, where rounding to "4K" would hide that requests are used up; then 380K, 2M. */
function formatCount(n: number): string {
  return n < 10_000 ? n.toLocaleString("en-US") : formatTokens(n);
}

/** "380K of 400K left", "49 left" or "400K"; null when the reply gave no counts. */
export function rateLimitText(limit: RateLimit, now: number): string | null {
  const remaining = remainingNow(limit, now);
  if (remaining === null) return limit.limit !== null ? formatCount(limit.limit) : null;
  if (limit.limit === null) return `${formatCount(remaining)} left`;
  return `${formatCount(remaining)} of ${formatCount(limit.limit)} left`;
}

/** "resets in 12s" while the reset is ahead, else null. */
export function resetText(limit: RateLimit, now: number): string | null {
  if (limit.resetsAt === null || limit.resetsAt <= now) return null;
  return `resets in ${formatDuration(limit.resetsAt - now)}`;
}

/** A reset is still ahead, so the text changes every second. */
export function hasPendingReset(limits: ProviderLimits | undefined, now: number): boolean {
  return limits?.rateLimits.some((l) => l.resetsAt !== null && l.resetsAt > now) ?? false;
}

/** The provider reported something worth a line in Settings. */
export function hasLimits(limits: ProviderLimits | undefined): limits is ProviderLimits {
  if (!limits) return false;
  const credit = limits.balance !== null && balanceText(limits.balance) !== null;
  return credit || limits.balanceError !== null || limits.rateLimits.length > 0;
}
