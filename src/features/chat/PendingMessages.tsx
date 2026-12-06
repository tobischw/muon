import type { AgentId, AgentStatus, ProjectId } from "@/lib/protocol";
import { atLeast } from "@/features/multiplayer/people";
import { QueuedAuthor } from "@/features/multiplayer/QueuedAuthor";
import { useRole, useWrittenByOthers } from "@/features/multiplayer/use-people";
import { cn } from "@/lib/utils";
import type { AgentState, QueuedMessage } from "@/store/agents";
import { isFresh, sendIn } from "@/lib/motion";
import { cancelQueued, interruptWith } from "./actions";
import { MessageAttachments } from "./attachments/MessageAttachments";
import { useDrafts } from "./drafts-store";
import { MessageText } from "./items/MessageText";
import { PENDING_ACTION_LABEL, pendingActions, type PendingAction, type PendingOwner } from "./pending-actions";
import { MODE_LABEL } from "./send-mode";

/** Messages sent while the agent works, faded until they reach it, at the end of the transcript. */
export function PendingMessages({ agent }: { agent: AgentState }) {
  return agent.queued.map((message) => (
    <PendingMessage key={message.id} agentId={agent.info.id} projectId={agent.info.projectId} status={agent.status} message={message} />
  ));
}

interface PendingMessageProps {
  agentId: AgentId;
  projectId: ProjectId;
  status: AgentStatus;
  message: QueuedMessage;
}

/** Yours sit on the right; someone else's on the left with their name, as sent messages do. */
function PendingMessage({ agentId, projectId, status, message }: PendingMessageProps) {
  const restore = useDrafts((s) => s.restore);
  const fromOthers = useWrittenByOthers(projectId, message.by);
  const approver = atLeast(useRole(projectId), "approver");
  const owner: PendingOwner = !fromOthers ? "yours" : approver ? "theirs, you approve" : "theirs";
  const run: Record<PendingAction, () => Promise<unknown>> = {
    interrupt: () => interruptWith(agentId, message.id),
    edit: async () => {
      if (await cancelQueued(agentId, message.id)) restore(agentId, message.text);
    },
    cancel: () => cancelQueued(agentId, message.id),
  };

  return (
    <div
      ref={isFresh(message.at) ? sendIn : undefined}
      className={cn("group flex max-w-[85%] flex-col gap-2", fromOthers ? "items-start self-start" : "items-end self-end")}
    >
      <QueuedAuthor projectId={projectId} by={message.by} />
      <MessageAttachments agentId={agentId} attachments={message.attachments} />
      <div
        className={cn(
          "rounded-2xl border border-dashed bg-muted/50 px-4 py-2.5 text-base whitespace-pre-wrap text-foreground/60",
          fromOthers ? "rounded-bl-md" : "rounded-br-md",
        )}
      >
        <div className="mb-0.5 flex items-center gap-3 text-xs text-muted-foreground">
          <span className="mr-auto font-medium">{MODE_LABEL[message.mode]}</span>
          <span className="flex gap-2 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
            {pendingActions(status, message, owner).map((action) => (
              <button key={action} type="button" onClick={() => void run[action]()} className="hover:text-foreground">
                {PENDING_ACTION_LABEL[action]}
              </button>
            ))}
          </span>
        </div>
        <MessageText text={message.text} />
      </div>
    </div>
  );
}
