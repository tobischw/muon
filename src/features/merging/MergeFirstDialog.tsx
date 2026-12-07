import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { setThreadArchived } from "@/features/chat/actions";
import { useAgents } from "@/store/agents-store";
import { commitAndMerge, mergeThread } from "./actions";
import { answerMergeFirst, dismissMergeFirst } from "./merge-first";
import { mergeFirstText } from "./merge-state";
import { useMergeStore } from "./merge-store";

/** Asked once when a thread with unmerged commits moves to Done: merge them first, or move it anyway. */
export function MergeFirstDialog() {
  const agentId = useMergeStore((s) => s.mergeFirst);
  const agent = useAgents((s) => (agentId ? s.agents[agentId] : undefined));
  const [busy, setBusy] = useState(false);
  const merge = agent?.merge;
  if (!agentId || !agent || !merge) return null;

  const conflicts = merge.conflicts ?? 0;
  const done = async () => {
    answerMergeFirst(agentId, merge.head);
    await setThreadArchived(agentId, true);
  };
  const mergeThenDone = async () => {
    setBusy(true);
    const merged = await (merge.uncommitted ? commitAndMerge : mergeThread)(agentId);
    setBusy(false);
    if (merged) await done();
  };

  return (
    <Dialog open onOpenChange={(open) => !open && dismissMergeFirst()}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>Merge first?</DialogTitle>
          <DialogDescription>{mergeFirstText(agent.info.title, merge)}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" onClick={() => void done()} disabled={busy}>
            Done anyway
          </Button>
          {conflicts === 0 && (
            <Button onClick={() => void mergeThenDone()} disabled={busy} autoFocus>
              {merge.uncommitted ? "Commit and merge" : "Merge"}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
