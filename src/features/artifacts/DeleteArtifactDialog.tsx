import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { deleteArtifact, dismissDeleteArtifact, useArtifactDeleteRequest } from "./delete";
import { artifactLabel } from "./kind";

/** Confirms deleting an artifact. Mounted once for the whole app. */
export function DeleteArtifactDialog() {
  const request = useArtifactDeleteRequest((s) => s.request);
  const [deleting, setDeleting] = useState(false);
  if (!request) return null;

  const confirm = async () => {
    setDeleting(true);
    const deleted = await deleteArtifact(request.agentId, request.path);
    setDeleting(false);
    if (deleted) dismissDeleteArtifact();
  };

  return (
    <Dialog open onOpenChange={(open) => !open && dismissDeleteArtifact()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Delete {artifactLabel(request.path)}?</DialogTitle>
          <DialogDescription>
            Artifacts aren't committed, so this can't be undone. The agent can write it again if asked.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" onClick={dismissDeleteArtifact}>
            Cancel
          </Button>
          <Button variant="destructive" onClick={() => void confirm()} disabled={deleting} autoFocus>
            Delete
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
