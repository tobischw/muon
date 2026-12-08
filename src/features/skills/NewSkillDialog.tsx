import { useState } from "react";
import { Segmented } from "@/components/Segmented";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import type { ProjectId, SkillList } from "@/lib/protocol";
import { askAgentToWrite, createSkill } from "./actions";
import { draftProblem, newSkillFolder, skillName, type NewSkillDraft, type NewSkillPlace } from "./new-skill";

const PLACES: Record<NewSkillPlace, string> = { project: "This project", personal: "Personal" };

interface NewSkillDialogProps {
  projectId: ProjectId;
  list: SkillList;
  /** The project is on this computer, so it can have skills of its own made here. */
  projectSkills: boolean;
  onClose: () => void;
}

/** A name and a description: Create writes the SKILL.md to fill in; or an agent writes it in a thread. */
export function NewSkillDialog({ projectId, list, projectSkills, onClose }: NewSkillDialogProps) {
  const [draft, setDraft] = useState<NewSkillDraft>({ name: "", description: "", place: projectSkills ? "project" : "personal" });
  const [busy, setBusy] = useState(false);
  const taken = list.skills.filter((s) => s.origin === draft.place).map((s) => s.path.split("/").at(-2) ?? s.name);
  const problem = draftProblem(draft, taken);

  const run = async (make: (projectId: ProjectId, draft: NewSkillDraft) => Promise<boolean>) => {
    if (problem || busy) return;
    setBusy(true);
    if (await make(projectId, draft)) onClose();
    setBusy(false);
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>New skill</DialogTitle>
          <DialogDescription>Instructions agents load when a task matches the description.</DialogDescription>
        </DialogHeader>
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            void run(createSkill);
          }}
        >
          <label className="flex flex-col gap-1.5 text-sm">
            Name
            <Input
              autoFocus
              value={draft.name}
              placeholder="release-notes"
              onChange={(e) => setDraft({ ...draft, name: skillName(e.target.value) })}
              className="font-mono"
            />
          </label>
          <label className="flex flex-col gap-1.5 text-sm">
            Description
            <Textarea
              value={draft.description}
              placeholder="Write release notes from the merged pull requests. Use when preparing a release."
              onChange={(e) => setDraft({ ...draft, description: e.target.value })}
              rows={3}
            />
          </label>
          <div className="flex items-center gap-3 text-sm">
            {projectSkills ? (
              <Segmented options={PLACES} value={draft.place} onChange={(place) => setDraft({ ...draft, place })} />
            ) : (
              <span>{PLACES.personal}</span>
            )}
            <span className="min-w-0 truncate font-mono text-xs text-muted-foreground">{newSkillFolder(draft.place, draft.name)}</span>
          </div>
          {draft.name && draft.description && problem && <p className="text-sm text-muted-foreground">{problem}</p>}
          <DialogFooter>
            <Button type="button" variant="ghost" disabled={Boolean(problem) || busy} onClick={() => void run(askAgentToWrite)}>
              Ask an agent to write it
            </Button>
            <Button type="submit" disabled={Boolean(problem) || busy}>
              Create
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
