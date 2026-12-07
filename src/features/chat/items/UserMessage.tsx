import { Clock, GitBranch } from "lucide-react";
import type { ReactNode } from "react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { cn } from "@/lib/utils";
import type { AgentId, Attachment, Participant } from "@/lib/protocol";
import { copyText } from "@/lib/os";
import { MessageAttachments } from "../attachments/MessageAttachments";
import { timeLabel } from "../sent-at";
import { MessageText } from "./MessageText";

interface UserMessageProps {
  agentId: AgentId;
  text: string;
  attachments: readonly Attachment[];
  label?: string;
  /** When it was sent, shown in its right-click menu. */
  at?: number;
  /** External agents the message is sent to; their mentions are marked. */
  mentions?: readonly Pick<Participant, "id" | "name" | "color">[];
  /** Skills it started with `/name`, shown as chips. */
  skills?: readonly string[];
  /** Who wrote it, above the bubble, in a thread more than one person writes in. */
  author?: ReactNode;
  /** Another person wrote it: the same bubble, on the left, as in a chat with them. */
  fromOthers?: boolean;
  /** Starts a fork from just before this message; omitted when no checkpoint exists for that point. */
  onBranch?: () => void;
}

export function UserMessage({ agentId, text, attachments, label, at, mentions, skills, author, fromOthers = false, onBranch }: UserMessageProps) {
  const menu = () => [
    [at !== undefined && { label: timeLabel("Sent", at), icon: Clock, disabled: true }],
    [
      { label: "Copy text", onSelect: () => copyText(text) },
      onBranch && { label: "Branch from here", icon: GitBranch, onSelect: onBranch },
    ],
  ];

  return (
    <ContextMenuFor items={menu}>
      <div className={cn("group relative flex max-w-[85%] flex-col gap-2", fromOthers ? "items-start self-start" : "items-end self-end")}>
        {author}
        <MessageAttachments agentId={agentId} attachments={attachments} />
        {/* A message can be files alone. */}
        {(text || label) && (
          <div
            className={cn(
              "selectable rounded-2xl border bg-muted px-4 py-2.5 text-base whitespace-pre-wrap",
              fromOthers ? "rounded-bl-md" : "rounded-br-md",
            )}
          >
            {label && <div className="mb-0.5 text-xs font-medium text-muted-foreground">{label}</div>}
            <MessageText text={text} mentions={mentions} skills={skills} />
          </div>
        )}
        {onBranch && (
          <button
            type="button"
            onClick={onBranch}
            className={cn(
              "absolute top-full mt-1 flex items-center",
              fromOthers ? "left-0" : "right-0",
              "gap-1 rounded-md border bg-background px-2 py-0.5 text-xs text-muted-foreground opacity-0 shadow-xs transition-opacity group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100",
            )}
          >
            <GitBranch className="size-3" />
            Branch from here
          </button>
        )}
      </div>
    </ContextMenuFor>
  );
}
