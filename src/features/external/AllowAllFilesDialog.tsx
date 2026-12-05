import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";

interface AllowAllFilesDialogProps {
  open: boolean;
  agentName: string;
  /** Where the files go, e.g. "river.example.com". */
  host: string | null;
  projectName: string | null;
  onConfirm: () => void;
  onCancel: () => void;
}

/** The plain warning before an external agent may read every file in a project without asking. */
export function AllowAllFilesDialog({ open, agentName, host, projectName, onConfirm, onCancel }: AllowAllFilesDialogProps) {
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onCancel()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Let {agentName} read any file?</DialogTitle>
          <DialogDescription asChild>
            <div className="flex flex-col gap-2">
              <p>
                {agentName} will be able to read every file in {projectName ?? "this project"} without asking, including code you
                haven&apos;t shown it. The files are sent to {host ?? "the agent's server"}.
              </p>
              <p>Secrets (.env files, keys and credentials) still need your OK each time.</p>
              <p>You can turn this off from the thread&apos;s Shared with menu or Settings → External agents.</p>
            </div>
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="destructive" onClick={onConfirm} autoFocus>
            Allow all files
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
