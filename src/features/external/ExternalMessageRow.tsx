import { ArtifactCard } from "@/features/artifacts/ArtifactCard";
import { Markdown } from "@/features/chat/items/Markdown";
import type { AgentId, Participant } from "@/lib/protocol";
import type { TranscriptItem } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { openPreferencesAt } from "@/features/preferences/host";
import { askedByLabel } from "./exchanges";
import { FileRequestCard } from "./FileRequestCard";
import { EXTERNAL_AGENTS } from "./settings";
import { ParticipantAvatar } from "./ParticipantAvatar";
import { replyNote } from "./reply";
import { SentFiles } from "./SentFiles";
import { useLiveReply } from "./store";

interface ExternalMessageRowProps {
  agentId: AgentId;
  participant: Pick<Participant, "id" | "name" | "icon" | "source">;
  reply: Extract<TranscriptItem, { kind: "external" }>;
  onStop: () => void;
}

/**
 * A reply from someone outside Muon: their avatar and name, then what they said, the files it was
 * sent (and any request to send more), and the files it sent back as artifacts. When the agent
 * asked rather than the user, a label says so and its question shows above the reply.
 */
export function ExternalMessageRow({ agentId, participant, reply, onStop }: ExternalMessageRowProps) {
  const { messageId, status, text, error, sent, skipped, received, fileRequests, question } = reply;
  // A subagent that asked is named; the thread's own agent is "the agent".
  const askedBySubagent = useAgents((s) =>
    question && question.agentId !== agentId ? (s.agents[question.agentId]?.info.title ?? "a subagent") : null,
  );
  const live = useLiveReply(messageId);
  const shown = status === "replying" ? live : text;
  const replying = status === "replying";
  const asking = replying && fileRequests.some((r) => r.decision === null);
  const note = replyNote(participant.name, status, error, asking);

  // The agent's own settings: file access, sharing, on or off.
  const openSettings = () => openPreferencesAt(EXTERNAL_AGENTS, participant.id);
  return (
    <div className="flex gap-3">
      <button type="button" onClick={openSettings} title={`${participant.name} settings`} className="mt-0.5 h-fit shrink-0 rounded-full">
        <ParticipantAvatar name={participant.name} icon={participant.icon} />
      </button>
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <div className="flex items-baseline gap-2 text-sm">
          <button type="button" onClick={openSettings} title={`${participant.name} settings`} className="font-medium hover:underline">
            {participant.name}
          </button>
          <span className="truncate text-xs text-muted-foreground">{participant.source}</span>
          {question && <span className="shrink-0 text-xs text-muted-foreground">· {askedByLabel(askedBySubagent)}</span>}
          {replying && (
            <button type="button" onClick={onStop} className="ml-auto shrink-0 text-xs text-muted-foreground hover:text-foreground">
              Stop
            </button>
          )}
        </div>
        {question && (
          <p className="selectable text-sm whitespace-pre-wrap text-muted-foreground">
            {question.text}
            {!question.sharesThread && <span className="text-xs"> · just this message</span>}
          </p>
        )}
        {shown && (
          <div className="min-w-0 selectable">
            {/* Another party wrote this: its images stay links, so showing it fetches nothing. */}
            <Markdown text={shown} loadImages={false} />
          </div>
        )}
        {fileRequests.map(({ request, decision, rule }) => (
          <FileRequestCard
            key={request.id}
            agentName={participant.name}
            host={participant.source}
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
