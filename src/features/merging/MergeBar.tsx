import { useState } from "react";
import { Button } from "@/components/ui/button";
import { useDone } from "@/features/agents/done-store";
import { COLUMN, COLUMN_INSET } from "@/features/chat/column";
import { openPanel } from "@/features/workspace/open";
import type { AgentId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { finishedTurn, type AgentState } from "@/store/agents";
import { cancelMerge, mergeAnyway, mergeThread, updateThread } from "./actions";
import { BAR_LABELS, barActions, promptKey, type BarAction, type MergePrompt } from "./merge-state";
import { remember } from "./merge-store";

/**
 * Above a thread's composer, in the place and style of "Done with this thread?": a merge being
 * prepared, or, once it's finished, its work that isn't on the project's branch yet (or that
 * branch's new commits), with what to do about it.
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
  const merge = run((thread) => mergeThread(thread, { quiet: true }));
  const onClick: Record<BarAction, () => void> = {
    merge,
    commitAndMerge: merge,
    cancel: run(cancelMerge),
    askAgain: merge,
    mergeAnyway: run(mergeAnyway),
    update: run(updateThread),
    review: () => openPanel({ kind: "sourceControl", rootId: id }),
    notYet,
  };

  return (
    <div className={cn(COLUMN, "pt-2")}>
      <div className={cn(COLUMN_INSET, "flex items-center gap-2 text-sm text-muted-foreground")}>
        <span className="mr-auto min-w-0 truncate">{prompt.line}</span>
        {prompt.kind === "waiting" && <span className="shrink-0">Waiting for someone to merge</span>}
        {barActions(prompt).map((action) => {
          const quiet = action === "review" || action === "notYet";
          return (
            <Button key={action} size="xs" variant={quiet ? "ghost" : "outline"} disabled={!quiet && busy} onClick={onClick[action]}>
              {BAR_LABELS[action]}
            </Button>
          );
        })}
      </div>
    </div>
  );
}
