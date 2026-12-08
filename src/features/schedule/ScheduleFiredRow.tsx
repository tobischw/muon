import { Clock, Repeat } from "lucide-react";
import { originLine } from "./recurring";

/**
 * Where a scheduled thread's transcript begins: why it started, or, for a run of a recurring
 * schedule, which one ("From the weekly dependency check"), with when and why on hover.
 */
export function ScheduleFiredRow({ reason, origin }: { reason: string; origin?: string }) {
  if (origin) {
    return (
      <div className="flex items-center gap-2.5 text-sm text-muted-foreground" title={reason}>
        <Repeat className="size-4 shrink-0" />
        <span>{originLine(origin)}</span>
      </div>
    );
  }
  return (
    <div className="flex items-center gap-2.5 text-sm text-muted-foreground">
      <Clock className="size-4 shrink-0" />
      <span>Started: {reason}</span>
    </div>
  );
}
