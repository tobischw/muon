import { Repeat } from "lucide-react";
import { Switch } from "radix-ui";
import { ROW_FOCUS, rowSurface } from "@/features/agents/tree";
import type { RecurringSchedule } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { ProblemMark } from "@/features/problems/ProblemMark";
import { problemsInLatestRun } from "@/features/problems/problems";
import { useAgents } from "@/store/agents-store";
import { lastRunLabel, nextRunLabel } from "./recurring";
import { openRecurringDialog, setRecurringEnabled } from "./recurring-store";

/**
 * A recurring schedule in the Scheduled group: its name, when it runs next ("Mon 9:00"), and an
 * on/off switch. A missed or failed last run is said after the next one, and problems its latest
 * run reported are marked. Clicking opens its settings and past runs.
 */
export function RecurringRow({ schedule, now }: { schedule: RecurringSchedule; now: number }) {
  const last = schedule.lastRun;
  const trouble = last && last.type !== "started" ? lastRunLabel(last, now) : null;
  const line = [nextRunLabel(schedule, now), trouble].filter(Boolean).join(" · ");
  const problems = useAgents((s) => problemsInLatestRun(s.agents, schedule.id));
  return (
    <div className={cn("group relative flex items-start", rowSurface(false))}>
      <button
        type="button"
        onClick={() => openRecurringDialog({ kind: "details", projectId: schedule.projectId, scheduleId: schedule.id })}
        className={cn("flex min-w-0 flex-1 items-start gap-2.5 py-2 pr-2 pl-2 text-left", ROW_FOCUS)}
      >
        <Repeat aria-label="Recurring" className="mt-[3px] size-3.5 shrink-0 text-muted-foreground" strokeWidth={2.25} />
        <span className="min-w-0 flex-1">
          <span className="flex items-baseline gap-2">
            <span className={cn("min-w-0 truncate text-[15px] leading-5 font-medium", !schedule.enabled && "text-muted-foreground")}>
              {schedule.title}
            </span>
            <ProblemMark count={problems} className="self-center" />
          </span>
          <span className="mt-0.5 block truncate text-xs leading-4 text-muted-foreground">{line}</span>
        </span>
      </button>
      <Switch.Root
        checked={schedule.enabled}
        onCheckedChange={(on) => void setRecurringEnabled(schedule, on)}
        aria-label={schedule.enabled ? `Turn off ${schedule.title}` : `Turn on ${schedule.title}`}
        title={schedule.enabled ? "On" : "Off"}
        className="mt-2.5 mr-2 inline-flex h-4 w-7 shrink-0 items-center rounded-full bg-input transition-colors outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 data-[state=checked]:bg-primary"
      >
        <Switch.Thumb className="pointer-events-none block size-3 rounded-full bg-background shadow-sm transition-transform data-[state=checked]:translate-x-[14px] data-[state=unchecked]:translate-x-0.5" />
      </Switch.Root>
    </div>
  );
}
