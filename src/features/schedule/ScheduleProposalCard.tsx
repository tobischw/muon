import { Clock, Repeat } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import type { AgentId, ProjectId, ScheduleProposal } from "@/lib/protocol";
import type { ScheduleProposalState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { openAgent } from "@/features/workspace/open";
import { resolveProposal } from "./actions";
import { draftFrom, editOf } from "./picker";
import { describeRecurrence, whenLabel } from "./recurring";
import { openRecurringDialog } from "./recurring-store";
import { baseLine, dependencies, dependencySummary, formatAt, triggerTime } from "./schedule";
import { ScheduleDialog } from "./ScheduleDialog";

interface ScheduleProposalCardProps {
  projectId: ProjectId;
  proposal: ScheduleProposal;
  state: ScheduleProposalState;
  threadId: AgentId | null;
  /** The recurring schedule confirming a recurring proposal made. */
  recurringId?: string;
}

/**
 * An agent's `schedule_thread` call: what would start and when, to confirm, edit or cancel. Work
 * that repeats is confirmed or cancelled here and edited once it's a schedule.
 */
export function ScheduleProposalCard({ projectId, proposal, state, threadId, recurringId }: ScheduleProposalCardProps) {
  const agents = useAgents((s) => s.agents);
  const [editing, setEditing] = useState(false);
  const Icon = proposal.recurring ? Repeat : Clock;

  if (state !== "pending") {
    const link = (title: string, open: () => void) => (
      <button type="button" onClick={open} className="text-foreground underline-offset-2 hover:underline">
        {title}
      </button>
    );
    return (
      <div className="flex min-h-7 items-center gap-2.5 text-muted-foreground">
        <Icon className="size-4 shrink-0" />
        <span className="truncate">
          {state === "cancelled" ? "Not scheduled" : "Scheduled"} ·{" "}
          {threadId && agents[threadId]
            ? link(agents[threadId].info.title, () => openAgent(threadId))
            : recurringId
              ? link(proposal.title, () => openRecurringDialog({ kind: "details", projectId, scheduleId: recurringId }))
              : proposal.title}
        </span>
      </div>
    );
  }

  if (proposal.recurring) {
    const plan = proposal.recurring;
    const first = plan.nextRun !== undefined ? `, first ${whenLabel(plan.nextRun, Date.now())}` : "";
    return (
      <div className="flex flex-col gap-3 rounded-lg border p-3">
        <div className="flex items-start gap-2.5">
          <Repeat className="mt-0.5 size-4 shrink-0 text-status-waiting" />
          <div className="flex min-w-0 flex-col gap-1">
            <div>
              <span className="font-medium">Repeats: {proposal.title}</span>
              <span className="text-muted-foreground">
                {" "}
                · {describeRecurrence(plan.recurrence)}
                {first}
              </span>
            </div>
            <div className="text-sm text-muted-foreground">
              Each run is a new thread from {plan.base ?? "the main branch"}
              {plan.fetchFirst && ", fetched first"}
            </div>
            <p className="line-clamp-3 text-sm whitespace-pre-wrap text-muted-foreground">{proposal.prompt}</p>
          </div>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button size="sm" onClick={() => void resolveProposal(proposal.id, {})}>
            Confirm
          </Button>
          <Button size="sm" variant="ghost" onClick={() => void resolveProposal(proposal.id, null)}>
            Cancel
          </Button>
        </div>
      </div>
    );
  }

  const deps = dependencies(agents, proposal.trigger);
  const time = triggerTime(proposal.trigger);
  const when = [
    deps.length > 0 && `starts after ${dependencySummary(deps)}`,
    time !== null && `${deps.length > 0 ? "then at" : "starts at"} ${formatAt(time, Date.now())}`,
  ].filter(Boolean);
  const base = baseLine(proposal.base, agents);

  return (
    <div className="flex flex-col gap-3 rounded-lg border p-3">
      <div className="flex items-start gap-2.5">
        <Clock className="mt-0.5 size-4 shrink-0 text-status-waiting" />
        <div className="flex min-w-0 flex-col gap-1">
          <div>
            <span className="font-medium">Scheduled: {proposal.title}</span>
            {when.length > 0 && <span className="text-muted-foreground"> · {when.join(", ")}</span>}
          </div>
          {base && <div className="text-sm text-muted-foreground">{base}</div>}
          <p className="line-clamp-3 text-sm whitespace-pre-wrap text-muted-foreground">{proposal.prompt}</p>
        </div>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" onClick={() => void resolveProposal(proposal.id, {})}>
          Confirm
        </Button>
        <Button size="sm" variant="outline" onClick={() => setEditing(true)}>
          Edit
        </Button>
        <Button size="sm" variant="ghost" onClick={() => void resolveProposal(proposal.id, null)}>
          Cancel
        </Button>
      </div>
      {editing && (
        <ScheduleDialog
          projectId={projectId}
          initial={draftFrom(proposal.prompt, proposal.trigger, proposal.title)}
          heading="Edit schedule"
          submitLabel="Schedule"
          onSubmit={async (draft) => {
            const created = await resolveProposal(proposal.id, editOf(draft));
            if (created === undefined) throw new Error("It wasn’t scheduled.");
          }}
          onClose={() => setEditing(false)}
        />
      )}
    </div>
  );
}
