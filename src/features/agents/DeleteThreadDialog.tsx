import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { api } from "@/lib/api";
import { isUnmerged, lostCommitsLine } from "@/features/merging/merge-state";
import { useAgents } from "@/store/agents-store";
import { dismissDelete, useDeleteRequest } from "./delete-thread";

/** Confirms deleting a thread; says exactly what goes and what stays. */
export function DeleteThreadDialog() {
  const agentId = useDeleteRequest((s) => s.agentId);
  const agent = useAgents((s) => (agentId ? s.agents[agentId] : undefined));
  const [deleting, setDeleting] = useState(false);
  if (!agentId || !agent) return null;

  const { title, branch } = agent.info;
  const confirm = async () => {
    setDeleting(true);
    try {
      await api.deleteThread(agentId);
      dismissDelete();
    } catch (err) {
      toast.error(`Couldn't delete ${title}`, { description: String(err) });
    } finally {
      setDeleting(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && dismissDelete()}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>Delete “{title}”?</DialogTitle>
          <DialogDescription>
            Its conversation, subagents and artifacts are deleted
            {branch?.startsWith("muon/") ? (
              <>
                , along with its worktree and the branch <code className="font-mono text-xs">{branch}</code>
              </>
            ) : null}
            . Your project folder and other branches aren’t touched. This can’t be undone.
          </DialogDescription>
          {agent.merge && isUnmerged(agent) && <p className="text-sm text-foreground">{lostCommitsLine(agent.merge)}</p>}
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" onClick={dismissDelete} disabled={deleting}>
            Cancel
          </Button>
          <Button variant="destructive" onClick={() => void confirm()} disabled={deleting} autoFocus>
            Delete thread
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
