import type { ProviderLimits } from "@/lib/protocol";
import { useNow } from "@/hooks/use-now";
import { formatRelative } from "@/features/artifacts/format";
import { balanceText, hasPendingReset, rateLimitText, resetText } from "./limits";

/** Credit and rate limits, as the provider last reported them. */
export function ProviderLimitsList({ limits }: { limits: ProviderLimits }) {
  const now = useNow(hasPendingReset(limits, Date.now()));
  const credit = limits.balance && balanceText(limits.balance);

  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-0.5 pl-5.5 text-sm">
      {(credit || limits.balanceError) && (
        <>
          <dt className="text-muted-foreground">Credit</dt>
          {credit ? (
            <dd className="tabular-nums">{credit}</dd>
          ) : (
            <dd className="text-muted-foreground" title={limits.balanceError ?? undefined}>
              Couldn't check
            </dd>
          )}
        </>
      )}
      {limits.rateLimits.map((limit) => {
        const text = rateLimitText(limit, now);
        if (!text) return null;
        // Without a reset time, the age says how stale the count is.
        const detail = resetText(limit, now) ?? (limit.resetsAt === null && limits.rateLimitsAt !== null ? formatRelative(limits.rateLimitsAt, now) : null);
        return (
          <div key={limit.name} className="contents">
            <dt className="text-muted-foreground">{limit.name}</dt>
            <dd className="tabular-nums">
              {text}
              {detail && <span className="text-muted-foreground"> · {detail}</span>}
            </dd>
          </div>
        );
      })}
    </dl>
  );
}
