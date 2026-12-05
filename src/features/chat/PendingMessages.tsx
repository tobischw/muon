import type { AgentId } from "@/lib/protocol";
import type { AgentState, QueuedMessage } from "@/store/agents";
import { isFresh, sendIn } from "@/lib/motion";
import { cancelQueued } from "./actions";
import { MessageAttachments } from "./attachments/MessageAttachments";
import { useDrafts } from "./drafts-store";
import { MessageText } from "./items/MessageText";
import { MODE_LABEL } from "./send-mode";

/** Messages sent while the agent works, faded until they reach it, at the end of the transcript. */
export function PendingMessages({ agent }: { agent: AgentState }) {
  return agent.queued.map((message) => <PendingMessage key={message.id} agentId={agent.info.id} message={message} />);
}

function PendingMessage({ agentId, message }: { agentId: AgentId; message: QueuedMessage }) {
  const restore = useDrafts((s) => s.restore);
  const edit = async () => {
    if (await cancelQueued(agentId, message.id)) restore(agentId, message.text);
  };

  return (
    <div ref={isFresh(message.at) ? sendIn : undefined} className="group flex max-w-[85%] flex-col items-end gap-2 self-end">
      <MessageAttachments agentId={agentId} attachments={message.attachments} />
      <div className="rounded-2xl rounded-br-md border border-dashed bg-muted/50 px-4 py-2.5 text-base whitespace-pre-wrap text-foreground/60">
        <div className="mb-0.5 flex items-center gap-3 text-xs text-muted-foreground">
          <span className="mr-auto font-medium">{MODE_LABEL[message.mode]}</span>
          <span className="flex gap-2 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
            {/* Editing puts the text back in the composer; its files are already sent, so it can't take them back. */}
            {message.attachments.length === 0 && (
              <button type="button" onClick={() => void edit()} className="hover:text-foreground">
                Edit
              </button>
            )}
            <button type="button" onClick={() => void cancelQueued(agentId, message.id)} className="hover:text-foreground">
              Cancel
            </button>
          </span>
        </div>
        <MessageText text={message.text} />
      </div>
    </div>
  );
}
