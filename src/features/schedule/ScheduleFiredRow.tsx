import { Clock } from "lucide-react";

/** Where a scheduled thread's transcript begins: why it started. */
export function ScheduleFiredRow({ reason }: { reason: string }) {
  return (
    <div className="flex items-center gap-2.5 text-sm text-muted-foreground">
      <Clock className="size-4 shrink-0" />
      <span>Started: {reason}</span>
    </div>
  );
}
