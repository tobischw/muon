import { Button } from "@/components/ui/button";
import { finishedTurn, type AgentState } from "@/store/agents";
import { useDone } from "@/features/agents/done-store";
import { archiveThread } from "./actions";

/** After a thread finishes a turn: a slim "Done with this thread?" ask, until answered for that turn. */
export function DonePrompt({ agent }: { agent: AgentState }) {
  const turn = finishedTurn(agent);
  const id = agent.info.id;
  const dismissed = useDone((s) => s.notYet[id] === turn);
  const dismiss = useDone((s) => s.dismiss);
  if (turn === null || dismissed) return null;

  return (
    <div className="px-4 pt-2">
      <div className="mx-auto flex max-w-3xl items-center gap-2 px-2 text-sm text-muted-foreground">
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
