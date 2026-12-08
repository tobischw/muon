import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { useAgents } from "@/store/agents-store";
import { mergeAndWait } from "./actions";
import { closeMergeDialog, takeMergeDialog, useMergeDialog } from "./merge-dialog";
import { mergeAsk } from "./merge-state";

/**
 * "Merge into main?", opened by an extension's `muon.mergeThread`. Only the Merge button merges: it
 * closes the dialog, and the extension hears how it went once the agent's turn ends.
 */
export function MergeThreadDialog() {
  const threadId = useMergeDialog((s) => s.request?.threadId);
  const agent = useAgents((s) => (threadId ? s.agents[threadId] : undefined));
  if (!threadId || !agent) return null;

  const ask = mergeAsk(agent.info.title, agent.merge);
  const merge = async () => {
    const request = takeMergeDialog();
    request?.resolve(await mergeAndWait(threadId));
  };

  return (
    <Dialog open onOpenChange={(open) => !open && closeMergeDialog(null)}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>{ask.heading}</DialogTitle>
          <DialogDescription>{ask.line}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" onClick={() => closeMergeDialog(null)}>
            {ask.canMerge ? "Cancel" : "Close"}
          </Button>
          {ask.canMerge && (
            <Button onClick={() => void merge()} autoFocus>
              {ask.commitFirst ? "Commit and merge" : "Merge"}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
