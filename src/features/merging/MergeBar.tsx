import { useState } from "react";
import { Button } from "@/components/ui/button";
import { useDone } from "@/features/agents/done-store";
import { COLUMN, COLUMN_INSET } from "@/features/chat/column";
import { openPanel } from "@/features/workspace/open";
import type { AgentId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { finishedTurn, type AgentState } from "@/store/agents";
import { askAgentToFix, commitAndMerge, mergeThread, updateThread } from "./actions";
import { promptKey, type MergePrompt } from "./merge-state";
import { remember } from "./merge-store";

/**
 * Above a finished thread's composer, in the place and style of "Done with this thread?": its work
 * that isn't on the project's branch yet, or that branch's new commits, with what to do about it.
 */
export function MergeBar({ agent, prompt }: { agent: AgentState; prompt: MergePrompt }) {
  const id = agent.info.id;
  const [busy, setBusy] = useState(false);
  const run = (step: (id: AgentId) => Promise<unknown>) => async () => {
    setBusy(true);
    try {
      await step(id);
    } finally {
      setBusy(false);
    }
  };
  // Not merging yet is also not done yet: neither bar comes back until something changes.
  const notYet = () => {
    if (agent.merge) remember("notYet", id, promptKey(agent.merge));
    const turn = finishedTurn(agent);
    if (turn !== null) useDone.getState().dismiss(id, turn);
  };

  return (
    <div className={cn(COLUMN, "pt-2")}>
      <div className={cn(COLUMN_INSET, "flex items-center gap-2 text-sm text-muted-foreground")}>
        <span className="mr-auto min-w-0 truncate">{prompt.line}</span>
        {prompt.kind === "merge" && (
          <Button size="xs" variant="outline" disabled={busy} onClick={run(prompt.commitFirst ? commitAndMerge : mergeThread)}>
            {prompt.commitFirst ? "Commit and merge" : "Merge"}
          </Button>
        )}
        {prompt.kind === "conflicts" && (
          <Button size="xs" variant="outline" disabled={busy} onClick={run(askAgentToFix)}>
            Ask the agent to fix
          </Button>
        )}
        {prompt.kind === "update" && (
          <Button size="xs" variant="outline" disabled={busy} onClick={run(updateThread)}>
            Update
          </Button>
        )}
        {prompt.kind === "waiting" && <span className="shrink-0">Waiting for someone to merge</span>}
        {prompt.kind !== "update" && (
          <Button size="xs" variant="ghost" onClick={() => openPanel({ kind: "changes", rootId: id })}>
            Review changes
          </Button>
        )}
        <Button size="xs" variant="ghost" onClick={notYet}>
          Not yet
        </Button>
      </div>
    </div>
  );
}
