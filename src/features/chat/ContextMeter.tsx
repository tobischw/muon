import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useProviderLimits } from "@/features/providers/use-provider-limits";
import type { ContextUsage } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { contextLines, percentLabel, providerOf, readContext, type ContextLevel } from "./context-meter";

const LEVEL_CLASS: Record<ContextLevel, string> = {
  normal: "text-muted-foreground",
  near: "text-status-waiting",
  full: "text-status-failed",
};

/** How full the agent's context is: a ring and a percent, with the details on hover. Hidden until it has replied. */
export function ContextMeter({ context }: { context: ContextUsage | null }) {
  if (!context) return null;
  const { fraction, level } = readContext(context);
  const percent = fraction === null ? null : percentLabel(fraction);

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span
          tabIndex={0}
          aria-label={percent ? `Context ${percent} full` : "Context"}
          className={cn("flex h-8 shrink-0 items-center gap-1 rounded-md px-1.5 text-xs tabular-nums", LEVEL_CLASS[level])}
        >
          <Ring fraction={fraction} />
          {percent}
        </span>
      </TooltipTrigger>
      <TooltipContent side="top" className="text-left">
        <ContextDetails context={context} />
      </TooltipContent>
    </Tooltip>
  );
}

/** Mounted only while the card is open, so provider limits are fetched on hover. */
function ContextDetails({ context }: { context: ContextUsage }) {
  const limits = useProviderLimits()[providerOf(context.model)];
  const lines = contextLines(context, limits?.rateLimits ?? [], Date.now());
  return (
    <div className="flex flex-col gap-0.5 tabular-nums">
      {lines.map((line) => (
        <span key={line}>{line}</span>
      ))}
    </div>
  );
}

const RADIUS = 5.5;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;

/** A thin track, filled clockwise from the top by `fraction`; only the track when that's unknown. */
function Ring({ fraction }: { fraction: number | null }) {
  return (
    <svg viewBox="0 0 14 14" className="size-3.5 -rotate-90" aria-hidden>
      <circle cx="7" cy="7" r={RADIUS} fill="none" stroke="currentColor" strokeOpacity={0.25} strokeWidth={1.5} />
      {fraction !== null && fraction > 0 && (
        <circle
          cx="7"
          cy="7"
          r={RADIUS}
          fill="none"
          stroke="currentColor"
          strokeWidth={1.5}
          strokeLinecap="round"
          strokeDasharray={CIRCUMFERENCE}
          strokeDashoffset={CIRCUMFERENCE * (1 - fraction)}
        />
      )}
    </svg>
  );
}
