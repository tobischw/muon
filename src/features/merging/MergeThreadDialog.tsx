import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { useAgents } from "@/store/agents-store";
import { commitAndMerge, mergeThread } from "./actions";
import { closeMergeDialog, useMergeDialog } from "./merge-dialog";
import { mergeAsk } from "./merge-state";

/** "Merge into main?", opened by an extension's `muon.mergeThread`. Only the Merge button merges. */
export function MergeThreadDialog() {
  const threadId = useMergeDialog((s) => s.request?.threadId);
  const agent = useAgents((s) => (threadId ? s.agents[threadId] : undefined));
  const [busy, setBusy] = useState(false);
  if (!threadId || !agent) return null;

  const ask = mergeAsk(agent.info.title, agent.merge);
  const merge = async () => {
    setBusy(true);
    const merged = await (ask.commitFirst ? commitAndMerge : mergeThread)(threadId);
    setBusy(false);
    closeMergeDialog(merged);
  };

  return (
    <Dialog open onOpenChange={(open) => !open && closeMergeDialog(null)}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>{ask.heading}</DialogTitle>
          <DialogDescription>{ask.line}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" onClick={() => closeMergeDialog(null)} disabled={busy}>
            {ask.canMerge ? "Cancel" : "Close"}
          </Button>
          {ask.canMerge && (
            <Button onClick={() => void merge()} disabled={busy} autoFocus>
              {ask.commitFirst ? "Commit and merge" : "Merge"}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
