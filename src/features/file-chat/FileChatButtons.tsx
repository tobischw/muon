import { MessageSquarePlus, MessagesSquare } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { chatAboutFile } from "./actions";

/**
 * The file header's way into a conversation about it: a new thread with the file as its subject,
 * or the file's own thread. Labels stay short; the thread's title is in the tooltip.
 */
export function FileChatButtons({ agentId, path }: { agentId: AgentId; path: string }) {
  const thread = useAgents((s) => {
    const rootId = s.agents[agentId]?.info.rootId;
    return rootId ? s.agents[rootId] : undefined;
  });
  return (
    <span className="flex items-center gap-1">
      <Button size="xs" variant="outline" onClick={() => chatAboutFile(agentId, path, "newThread")} title="Start a new thread about this file">
        <MessageSquarePlus className="size-3.5" />
        Chat about file
      </Button>
      {thread && (
        <Button
          size="xs"
          variant="ghost"
          onClick={() => chatAboutFile(agentId, path, "thread")}
          title={`Ask “${thread.info.title}” about this file`}
          className="text-muted-foreground"
        >
          <MessagesSquare className="size-3.5" />
          Ask thread
        </Button>
      )}
    </span>
  );
}
