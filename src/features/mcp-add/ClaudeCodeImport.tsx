import { useMemo, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { useLoad } from "@/hooks/use-load";
import { api } from "@/lib/api";
import type { ProjectId } from "@/lib/protocol";
import { addServers } from "./actions";
import { CandidateList } from "./CandidateList";
import { claudeCodeCandidates } from "./claude-import";
import { togglePicked, type Candidate } from "./snippet";

/** "Import from Claude Code", shown only when `~/.claude.json` has user-scope servers. */
export function ClaudeCodeImport({ projectId }: { projectId: ProjectId }) {
  const load = useLoad("claude-code-mcp", () => api.claudeCodeMcpServers());
  const candidates = useMemo(() => (load.status === "ready" ? claudeCodeCandidates(load.data) : []), [load]);
  const [open, setOpen] = useState(false);
  if (candidates.length === 0) return null;
  return (
    <>
      <Button size="sm" variant="ghost" onClick={() => setOpen(true)}>
        Import from Claude Code
      </Button>
      {open && <ImportDialog projectId={projectId} candidates={candidates} onClose={() => setOpen(false)} />}
    </>
  );
}

interface ImportDialogProps {
  projectId: ProjectId;
  candidates: Candidate[];
  onClose: () => void;
}

function ImportDialog({ projectId, candidates, onClose }: ImportDialogProps) {
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [saving, setSaving] = useState(false);

  const save = async () => {
    setSaving(true);
    const adds = candidates.flatMap((c) => (c.add && picked.has(c.name) ? [c.add] : []));
    const failed = await addServers(projectId, adds);
    setSaving(false);
    if (failed.length === 0) onClose();
    else setPicked(new Set(failed));
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="flex max-h-[85vh] flex-col gap-4 sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Import from Claude Code</DialogTitle>
        </DialogHeader>
        <CandidateList
          candidates={candidates}
          picked={picked}
          onToggle={(name) => setPicked((p) => togglePicked(p, name))}
        />
        <DialogFooter className="items-center">
          <span className="mr-auto text-sm text-muted-foreground">For all projects</span>
          <Button variant="ghost" onClick={onClose} disabled={saving}>
            Cancel
          </Button>
          <Button onClick={() => void save()} disabled={picked.size === 0 || saving}>
            Import
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
