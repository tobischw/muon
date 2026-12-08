import { useEffect, useMemo, useState } from "react";
import { Ellipsis, MessageSquarePlus, Pencil } from "lucide-react";
import { DropdownMenuFor } from "@/components/DropdownMenuFor";
import { Segmented } from "@/components/Segmented";
import { Button } from "@/components/ui/button";
import { Markdown } from "@/features/chat/items/Markdown";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { useLoad } from "@/hooks/use-load";
import { api } from "@/lib/api";
import type { ProjectId } from "@/lib/protocol";
import { askAgentToChange, openSkillInEditor } from "./actions";
import { DeleteSkillDialog } from "./DeleteSkillDialog";
import { folderLabel, groupSkills, stateLabel } from "./grouping";
import { skillMenu } from "./skill-menu";
import { splitSkillFile } from "./skill-file";
import { useSkills } from "./store";

type Mode = "preview" | "source";
const MODES: Record<Mode, string> = { preview: "Preview", source: "Source" };

interface SkillFileViewProps {
  projectId: ProjectId;
  /** The skill's SKILL.md. */
  path: string;
}

/** A skill's SKILL.md, read-only: its instructions rendered, or the file as it is. Re-read when skills change. */
export function SkillFileView({ projectId, path }: SkillFileViewProps) {
  const { list } = useSkills(projectId);
  const row = useMemo(() => (list ? groupSkills(list).flatMap((g) => g.rows).find((r) => r.skill.path === path) : undefined), [list, path]);
  // Every refetch of the list may follow an edit on disk.
  const [version, setVersion] = useState(0);
  useEffect(() => setVersion((v) => v + 1), [list]);
  const load = useLoad(`${projectId}\0${path}\0${version}`, () => api.readSkillFile(projectId, path));
  const [mode, setMode] = useState<Mode>("preview");
  const [deleting, setDeleting] = useState(false);

  if (list && !row) return <PanelMessage>This skill isn't there any more.</PanelMessage>;
  if (load.status === "error") return <PanelMessage>Couldn't read this skill: {load.error}</PanelMessage>;
  if (!row || load.status === "loading") return <PanelMessage>Loading…</PanelMessage>;
  const { skill } = row;
  const editable = row.local && skill.origin !== "extension";
  const reason = stateLabel(row.state);
  const { body } = splitSkillFile(load.data);

  return (
    <div className="flex h-full min-h-0 flex-col bg-background">
      <header className="flex items-start gap-3 border-b px-4 py-3">
        <div className="min-w-0 flex-1">
          <h1 className="truncate text-lg font-semibold">{skill.name}</h1>
          <p className="truncate font-mono text-xs text-muted-foreground" title={skill.path}>
            {folderLabel(skill)}
            {reason && <span className="font-sans"> · {reason}</span>}
          </p>
        </div>
        <Segmented options={MODES} value={mode} onChange={setMode} />
        {editable && (
          <>
            <Button size="sm" variant="ghost" onClick={() => openSkillInEditor(projectId, skill)}>
              <Pencil />
              Open in editor
            </Button>
            <Button size="sm" variant="ghost" onClick={() => askAgentToChange(projectId, skill)}>
              <MessageSquarePlus />
              Ask an agent
            </Button>
          </>
        )}
        <DropdownMenuFor items={() => skillMenu(projectId, row, () => setDeleting(true))}>
          <Button size="icon-sm" variant="ghost" aria-label="More">
            <Ellipsis />
          </Button>
        </DropdownMenuFor>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {mode === "preview" ? (
          <div className="selectable mx-auto max-w-3xl px-6 py-4">
            {skill.description && <p className="mb-4 text-muted-foreground">{skill.description}</p>}
            <Markdown text={body} loadImages={false} />
          </div>
        ) : (
          <pre className="selectable px-4 py-3 font-mono text-[13px] leading-relaxed whitespace-pre-wrap">{load.data}</pre>
        )}
      </div>
      {deleting && <DeleteSkillDialog projectId={projectId} skill={skill} onClose={() => setDeleting(false)} />}
    </div>
  );
}
