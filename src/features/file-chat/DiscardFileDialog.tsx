import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { discardFile, dismissDiscardFile, useDiscardRequest } from "./actions";

/** Confirms discarding a file's changes. Mounted once for the whole app. */
export function DiscardFileDialog() {
  const request = useDiscardRequest((s) => s.request);
  const [discarding, setDiscarding] = useState(false);
  if (!request) return null;

  const confirm = async () => {
    setDiscarding(true);
    const discarded = await discardFile(request.agentId, request.path);
    setDiscarding(false);
    if (discarded) dismissDiscardFile();
  };

  return (
    <Dialog open onOpenChange={(open) => !open && dismissDiscardFile()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Discard changes to {request.path.split("/").pop()}?</DialogTitle>
          <DialogDescription>The file goes back to how it was when the thread started.</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" onClick={dismissDiscardFile}>
            Cancel
          </Button>
          <Button variant="destructive" onClick={() => void confirm()} disabled={discarding} autoFocus>
            Discard
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
