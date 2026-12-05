import { Button } from "@/components/ui/button";
import { finishedTurn, type AgentState } from "@/store/agents";
import { useDone } from "@/features/agents/done-store";
import { cn } from "@/lib/utils";
import { archiveThread } from "./actions";
import { COLUMN, COLUMN_INSET } from "./column";

/** After a thread finishes a turn: a slim "Done with this thread?" ask, until answered for that turn. */
export function DonePrompt({ agent }: { agent: AgentState }) {
  const turn = finishedTurn(agent);
  const id = agent.info.id;
  const dismissed = useDone((s) => s.notYet[id] === turn);
  const dismiss = useDone((s) => s.dismiss);
  if (turn === null || dismissed) return null;

  return (
    <div className={cn(COLUMN, "pt-2")}>
      <div className={cn(COLUMN_INSET, "flex items-center gap-2 text-sm text-muted-foreground")}>
        <span className="mr-auto">Done with this thread?</span>
        <Button size="xs" variant="outline" onClick={() => void archiveThread(id, true)}>
          Move to Done
        </Button>
        <Button size="xs" variant="ghost" onClick={() => dismiss(id, turn)}>
          Not yet
        </Button>
      </div>
    </div>
  );
}
