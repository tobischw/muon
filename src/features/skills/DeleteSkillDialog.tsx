import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import type { ProjectId, SkillInfo } from "@/lib/protocol";
import { deleteSkill } from "./actions";
import { folderLabel } from "./grouping";

/** Confirms deleting a skill's folder, with every file in it. */
export function DeleteSkillDialog({ projectId, skill, onClose }: { projectId: ProjectId; skill: SkillInfo; onClose: () => void }) {
  const [deleting, setDeleting] = useState(false);
  const confirm = async () => {
    setDeleting(true);
    if (await deleteSkill(projectId, skill)) onClose();
    setDeleting(false);
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>Delete {skill.name}?</DialogTitle>
          <DialogDescription>
            Deletes <code className="font-mono text-xs">{folderLabel(skill)}</code> and everything in it.
            {skill.origin === "project" ? " Committed versions stay in the project's history." : " This can't be undone."}
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" onClick={onClose} disabled={deleting}>
            Cancel
          </Button>
          <Button variant="destructive" onClick={() => void confirm()} disabled={deleting} autoFocus>
            Delete skill
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
