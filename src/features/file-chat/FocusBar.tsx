import { Undo2 } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { StatusGlyph } from "@/features/agents/StatusGlyph";
import { Segmented } from "@/features/preview/Segmented";
import { requestDiscardFile } from "./actions";

export type FocusView = "file" | "changes";
const VIEWS: Record<FocusView, string> = { file: "File", changes: "Changes" };

interface FocusBarProps {
  threadId: AgentId;
  path: string;
  view: FocusView;
  onViewChange: (view: FocusView) => void;
  /** More controls before Discard, e.g. the diff's. */
  children?: ReactNode;
}

/** Over a file a conversation is about: its thread's status, File | Changes, and discarding the changes. */
export function FocusBar({ threadId, path, view, onViewChange, children }: FocusBarProps) {
  const thread = useAgents((s) => s.agents[threadId]);
  return (
    <header className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
      {thread && (
        <span title={`In ${thread.info.title}`}>
          <StatusGlyph status={thread.status} agentColor={thread.info.color} />
        </span>
      )}
      <span className="min-w-0 truncate font-mono text-[13px]" title={path}>
        {path}
      </span>
      <span className="flex-1" />
      {children}
      <Segmented options={VIEWS} value={view} onChange={onViewChange} />
      <Button
        size="icon"
        variant="ghost"
        className="size-8"
        aria-label="Discard changes…"
        title="Discard changes…"
        onClick={() => requestDiscardFile(threadId, path)}
      >
        <Undo2 className="size-4" />
      </Button>
    </header>
  );
}
