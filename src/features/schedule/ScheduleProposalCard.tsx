import { Clock } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import type { AgentId, ProjectId, ScheduleProposal } from "@/lib/protocol";
import type { ScheduleProposalState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { openAgent } from "@/features/workspace/open";
import { resolveProposal } from "./actions";
import { draftFrom, editOf } from "./picker";
import { baseLine, dependencies, dependencySummary, formatAt, triggerTime } from "./schedule";
import { ScheduleDialog } from "./ScheduleDialog";

interface ScheduleProposalCardProps {
  projectId: ProjectId;
  proposal: ScheduleProposal;
  state: ScheduleProposalState;
  threadId: AgentId | null;
}

/** An agent's `schedule_thread` call: what would start and when, to confirm, edit or cancel. */
export function ScheduleProposalCard({ projectId, proposal, state, threadId }: ScheduleProposalCardProps) {
  const agents = useAgents((s) => s.agents);
  const [editing, setEditing] = useState(false);

  if (state !== "pending") {
    return (
      <div className="flex min-h-7 items-center gap-2.5 text-muted-foreground">
        <Clock className="size-4 shrink-0" />
        <span className="truncate">
          {state === "cancelled" ? "Not scheduled" : "Scheduled"} ·{" "}
          {threadId && agents[threadId] ? (
            <button type="button" onClick={() => openAgent(threadId)} className="text-foreground underline-offset-2 hover:underline">
              {agents[threadId].info.title}
            </button>
          ) : (
            proposal.title
          )}
        </span>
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
