import { Repeat } from "lucide-react";
import { Switch } from "radix-ui";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { STATUS_LABEL } from "@/features/agents/status";
import { openAgent } from "@/features/workspace/open";
import { useNow } from "@/hooks/use-now";
import type { RecurringSchedule } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { ProblemMark } from "@/features/problems/ProblemMark";
import { problemsIn } from "@/features/problems/problems";
import { describeRecurrence, lastRunLabel, nextRunLabel, runsOf, whenLabel } from "./recurring";
import { deleteRecurring, openRecurringDialog, runRecurringNow, setRecurringEnabled, skipNextRun } from "./recurring-store";

/**
 * A recurring schedule's settings and the threads its runs started, newest first and live (marked
 * when a run reported problems), with Run now, Skip next, Edit and Delete.
 */
export function RecurringDetails({ schedule, onClose }: { schedule: RecurringSchedule; onClose: () => void }) {
  const agents = useAgents((s) => s.agents);
  const runs = runsOf(agents, schedule.id);
  const now = useNow(true, 60_000);
  const last = schedule.lastRun;
  const trouble = last && last.type !== "started" ? last : null;
  const base = schedule.base ?? "the main branch";
  const open = (id: string) => {
    onClose();
    openAgent(id);
  };

  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && onClose()}>
      <DialogContent className="flex max-h-[85vh] flex-col gap-5 sm:max-w-lg">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Repeat className="size-4 shrink-0 text-muted-foreground" />
            <span className="truncate">{schedule.title}</span>
          </DialogTitle>
        </DialogHeader>
        <section className="flex items-start justify-between gap-4">
          <div className="flex min-w-0 flex-col gap-0.5">
            <span>{describeRecurrence(schedule.recurrence)}</span>
            <span className="text-sm text-muted-foreground">
              {schedule.enabled ? `Next ${nextRunLabel(schedule, now)}` : "Off"} · {schedule.timeZone}
            </span>
            {trouble && (
              <span className="text-sm text-muted-foreground">
                {lastRunLabel(trouble, now)}
                {trouble.type === "failed" && `: ${trouble.error}`}
              </span>
            )}
          </div>
          <Switch.Root
            checked={schedule.enabled}
            onCheckedChange={(on) => void setRecurringEnabled(schedule, on)}
            aria-label={schedule.enabled ? "Turn off" : "Turn on"}
            className="mt-1 inline-flex h-5 w-9 shrink-0 items-center rounded-full bg-input transition-colors outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 data-[state=checked]:bg-primary"
          >
            <Switch.Thumb className="pointer-events-none block size-4 rounded-full bg-background shadow-sm transition-transform data-[state=checked]:translate-x-[18px] data-[state=unchecked]:translate-x-0.5" />
          </Switch.Root>
        </section>
        <p className="selectable line-clamp-6 whitespace-pre-wrap">{schedule.prompt}</p>
        <p className="text-sm text-muted-foreground">
          Each run is a new thread from {base}
          {schedule.fetchFirst && ", fetched first"}.
        </p>
        <section className="flex min-h-0 flex-col gap-1">
          <h2 className="text-sm text-muted-foreground">Runs</h2>
          {runs.length === 0 && <p className="text-sm text-muted-foreground">None yet.</p>}
          <ul className="-mx-2 min-h-0 overflow-y-auto">
            {runs.map((run) => (
              <li key={run.info.id}>
                <button
                  type="button"
                  onClick={() => open(run.info.id)}
                  className="flex w-full min-w-0 items-center gap-2.5 rounded-md px-2 py-1.5 text-left hover:bg-accent"
                >
                  <StatusGlyph status={run.status} />
                  <span className="min-w-0 truncate">{run.info.title}</span>
                  <ProblemMark count={problemsIn(agents, run.info.id)} />
                  <span className="flex-1" />
                  <span className="shrink-0 text-xs text-muted-foreground">
                    {run.archived ? "Done" : STATUS_LABEL[run.status]} · {whenLabel(run.info.createdAt, now)}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>
        <DialogFooter className="flex-wrap gap-2 sm:justify-start">
          <Button size="sm" onClick={() => void runRecurringNow(schedule)}>
            Run now
          </Button>
          <Button size="sm" variant="outline" disabled={!schedule.enabled} onClick={() => void skipNextRun(schedule)}>
            Skip next
          </Button>
          <Button size="sm" variant="outline" onClick={() => openRecurringDialog({ kind: "edit", projectId: schedule.projectId, scheduleId: schedule.id })}>
            Edit
          </Button>
          <Button
            size="sm"
            variant="ghost"
            className="sm:ml-auto"
            onClick={() => {
              onClose();
              void deleteRecurring(schedule);
            }}
          >
            Delete
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
