import { Archive } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { DoneSince } from "@/features/agents/DoneSince";
import { archiveThread } from "./actions";

/** A quiet strip atop any agent whose thread is in Done, with a way back. */
export function DoneBanner({ rootId }: { rootId: AgentId }) {
  const root = useAgents((s) => s.agents[rootId]);
  if (!root?.archived) return null;

  return (
    <div className="flex items-center gap-2 border-b bg-muted/40 px-4 py-1.5 text-xs text-muted-foreground">
      <Archive className="size-3.5 shrink-0" />
      <span className="min-w-0 truncate">
        <DoneSince agent={root} />
      </span>
      <Button size="xs" variant="ghost" className="ml-auto" onClick={() => void archiveThread(rootId, false)}>
        Reopen
      </Button>
    </div>
  );
}
