import { FileText, Undo2 } from "lucide-react";
import { FileLink } from "@/features/chat/items/media/FileLink";
import type { AgentId } from "@/lib/protocol";
import { openFileChanges } from "./actions";

/** In the transcript: a conversation about this file started, or its changes were discarded. */
export function FocusRow({ threadId, path, discarded }: { threadId: AgentId; path: string; discarded: boolean }) {
  const Icon = discarded ? Undo2 : FileText;
  return (
    <div className="flex items-center gap-2.5 text-sm text-muted-foreground">
      <Icon className="size-4 shrink-0" />
      <span className="min-w-0 truncate">
        {discarded ? "Discarded changes to " : "About "}
        <FileLink fileRef={{ path }} className="font-mono text-[13px] text-foreground/85">
          {path}
        </FileLink>
      </span>
      {!discarded && (
        <button type="button" onClick={() => openFileChanges(threadId, path)} className="shrink-0 text-xs hover:text-foreground">
          Changes
        </button>
      )}
    </div>
  );
}
