import { ArtifactCard } from "@/features/artifacts/ArtifactCard";
import { Markdown } from "@/features/chat/items/Markdown";
import type { AgentId, Participant } from "@/lib/protocol";
import type { TranscriptItem } from "@/store/agents";
import { FileRequestCard } from "./FileRequestCard";
import { ParticipantAvatar } from "./ParticipantAvatar";
import { replyNote } from "./reply";
import { SentFiles } from "./SentFiles";
import { useLiveReply } from "./store";

interface ExternalMessageRowProps {
  agentId: AgentId;
  participant: Pick<Participant, "name" | "icon" | "source">;
  reply: Extract<TranscriptItem, { kind: "external" }>;
  onStop: () => void;
}

/**
 * A reply from someone outside Muon: their avatar and name, then what they said, the files it was
 * sent (and any request to send more), and the files it sent back as artifacts.
 */
export function ExternalMessageRow({ agentId, participant, reply, onStop }: ExternalMessageRowProps) {
  const { messageId, status, text, error, sent, skipped, received, fileRequests } = reply;
  const live = useLiveReply(messageId);
  const shown = status === "replying" ? live : text;
  const replying = status === "replying";
  const asking = replying && fileRequests.some((r) => r.decision === null);
  const note = replyNote(participant.name, status, error, asking);

  return (
    <div className="flex gap-3">
      <ParticipantAvatar name={participant.name} icon={participant.icon} className="mt-0.5" />
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <div className="flex items-baseline gap-2 text-sm">
          <span className="font-medium">{participant.name}</span>
          <span className="truncate text-xs text-muted-foreground">{participant.source}</span>
          {replying && (
            <button type="button" onClick={onStop} className="ml-auto shrink-0 text-xs text-muted-foreground hover:text-foreground">
              Stop
            </button>
          )}
        </div>
        {shown && (
          <div className="min-w-0 selectable">
            <Markdown text={shown} />
          </div>
        )}
        {fileRequests.map(({ request, decision, rule }) => (
          <FileRequestCard
            key={request.id}
            agentName={participant.name}
            request={request}
            decision={decision}
            rule={rule}
            pending={replying && decision === null}
          />
        ))}
        <SentFiles name={participant.name} sent={sent} skipped={skipped} />
        {received.map((file) => (
          <ArtifactCard key={file.path} agentId={agentId} path={file.path} />
        ))}
        {note && <p className={asking || !replying ? "text-sm text-muted-foreground" : "animate-pulse text-sm text-muted-foreground"}>{note}</p>}
      </div>
    </div>
  );
}
