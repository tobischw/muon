import type { AgentId, AgentStatus, ProjectId } from "@/lib/protocol";
import { QueuedAuthor } from "@/features/multiplayer/QueuedAuthor";
import type { AgentState, QueuedMessage } from "@/store/agents";
import { isFresh, sendIn } from "@/lib/motion";
import { cancelQueued, interruptWith } from "./actions";
import { MessageAttachments } from "./attachments/MessageAttachments";
import { useDrafts } from "./drafts-store";
import { MessageText } from "./items/MessageText";
import { PENDING_ACTION_LABEL, pendingActions, type PendingAction } from "./pending-actions";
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

function PendingMessage({ agentId, projectId, status, message }: PendingMessageProps) {
  const restore = useDrafts((s) => s.restore);
  const run: Record<PendingAction, () => Promise<unknown>> = {
    interrupt: () => interruptWith(agentId, message.id),
    edit: async () => {
      if (await cancelQueued(agentId, message.id)) restore(agentId, message.text);
    },
    cancel: () => cancelQueued(agentId, message.id),
  };

  return (
    <div ref={isFresh(message.at) ? sendIn : undefined} className="group flex max-w-[85%] flex-col items-end gap-2 self-end">
      <MessageAttachments agentId={agentId} attachments={message.attachments} />
      <div className="rounded-2xl rounded-br-md border border-dashed bg-muted/50 px-4 py-2.5 text-base whitespace-pre-wrap text-foreground/60">
        <div className="mb-0.5 flex items-center gap-3 text-xs text-muted-foreground">
          <span className="mr-auto font-medium">
            <QueuedAuthor projectId={projectId} by={message.by} />
            {MODE_LABEL[message.mode]}
          </span>
          <span className="flex gap-2 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
            {pendingActions(status, message).map((action) => (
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
