import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { useTabs } from "@/features/workspace/tabs-store";
import { api } from "@/lib/api";
import type { MemberInfo, ProjectId } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { removeConfirm, stopSharingConfirm, type ConfirmText } from "./host-controls";

interface ConfirmProps extends ConfirmText {
  run: () => Promise<void>;
  onClose: () => void;
}

function Confirm({ title, lines, action, run, onClose }: ConfirmProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const go = async () => {
    setBusy(true);
    try {
      await run();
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
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{lines.join(" ")}</DialogDescription>
        </DialogHeader>
        {error && <p className="selectable text-sm text-status-failed">{error}</p>}
        <DialogFooter>
          <Button variant="ghost" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button variant="destructive" onClick={() => void go()} disabled={busy} autoFocus>
            {action}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function useProjectName(projectId: ProjectId): string {
  return useWorkspace((s) => s.projects.find((p) => p.id === projectId)?.name ?? "this project");
}

/** Leaving a project someone shared with you (ux §11). */
export function LeaveDialog({ projectId, onClose }: { projectId: ProjectId; onClose: () => void }) {
  const name = useProjectName(projectId);
  const leave = async () => {
    await api.leaveProject(projectId);
    const tab = useTabs.getState().tabs.find((t) => t.kind === "project" && t.projectId === projectId);
    if (tab) useTabs.getState().close(tab.id);
    await useWorkspace.getState().load();
  };
  return (
    <Confirm
      title={`Leave ${name}?`}
      lines={["Your queued messages are withdrawn.", "Turns running on your account pause, and others can continue them on theirs.", "Your threads stay."]}
      action="Leave"
      run={leave}
      onClose={onClose}
    />
  );
}

/** Removing someone from a project (ux §11). */
export function RemoveMemberDialog({ projectId, member, onClose }: { projectId: ProjectId; member: MemberInfo; onClose: () => void }) {
  const name = useProjectName(projectId);
  return <Confirm {...removeConfirm(member.label, name)} run={() => api.removeMember(projectId, member.id)} onClose={onClose} />;
}

/** Stopping sharing one of this Mac's projects (ux §11). */
export function StopSharingDialog({ projectId, onClose }: { projectId: ProjectId; onClose: () => void }) {
  const name = useProjectName(projectId);
  return <Confirm {...stopSharingConfirm(name)} run={() => api.stopSharing(projectId)} onClose={onClose} />;
}
