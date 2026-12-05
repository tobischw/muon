import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import type { RunnerSummary } from "@/lib/protocol";
import { removeRunner } from "./store";

interface RemoveRunnerDialogProps {
  runner: RunnerSummary;
  onClose: () => void;
}

/** Confirms removing a runner: its threads leave this Mac but keep running there. */
export function RemoveRunnerDialog({ runner, onClose }: RemoveRunnerDialogProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const remove = async () => {
    setBusy(true);
    try {
      await removeRunner(runner.id);
      onClose();
    } catch (err) {
      setError(String(err));
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Remove {runner.name}?</DialogTitle>
          <DialogDescription>
            Its threads keep running on {runner.name} but leave this Mac. Branches already synced stay in your repos.
          </DialogDescription>
        </DialogHeader>
        {error && <p className="selectable text-sm text-status-failed">{error}</p>}
        <DialogFooter>
          <Button variant="ghost" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button variant="destructive" onClick={() => void remove()} disabled={busy} autoFocus>
            Remove
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
