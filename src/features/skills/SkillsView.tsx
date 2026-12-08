import { useMemo, useState } from "react";
import { Ellipsis, Plus, Store } from "lucide-react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { DropdownMenuFor } from "@/components/DropdownMenuFor";
import { SearchField } from "@/components/search/SearchField";
import { Button } from "@/components/ui/button";
import { browseSkills } from "@/features/extensions/browse";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import type { ProjectId, SkillInfo } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { openSkill } from "./actions";
import { DeleteSkillDialog } from "./DeleteSkillDialog";
import { folderLabel, groupSkills, stateLabel, type SkillGroup, type SkillRow } from "./grouping";
import { NewSkillDialog } from "./NewSkillDialog";
import { skillMenu } from "./skill-menu";
import { useSkills } from "./store";

/**
 * Every skill agents in the project can get, grouped by where it comes from, with the ones that
 * aren't used marked and why. Click one to read its SKILL.md.
 */
export function SkillsView({ projectId }: { projectId: ProjectId }) {
  const { list, error } = useSkills(projectId);
  const [query, setQuery] = useState("");
  const [creating, setCreating] = useState(false);
  const [deleting, setDeleting] = useState<SkillInfo | null>(null);
  const groups = useMemo(() => (list ? groupSkills(list, query) : []), [list, query]);

  if (!list) return <PanelMessage>{error ? `Skills aren't available: ${error}` : "Loading skills…"}</PanelMessage>;
  const local = list.projectFolder !== undefined;
  const matches = groups.reduce((n, g) => n + g.rows.length, 0);
  const menu = (row: SkillRow) => skillMenu(projectId, row, () => setDeleting(row.skill));

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-1 px-2 pt-2 pb-1">
        <SearchField value={query} onChange={setQuery} label="Search skills" count={query ? matches : null} className="min-w-0 flex-1" />
        <Button size="icon-sm" variant="ghost" title="New skill" aria-label="New skill" onClick={() => setCreating(true)}>
          <Plus />
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        {groups.map((group) => (
          <Group key={group.key} group={group} openRow={(row, keep) => row.local && openSkill(projectId, row.skill, { keep })} menu={menu} />
        ))}
        {query && matches === 0 && <p className="px-2 py-3 text-sm text-muted-foreground">No skills match.</p>}
      </div>
      <div className="border-t px-2 py-1.5">
        <Button size="sm" variant="ghost" className="text-muted-foreground" onClick={browseSkills}>
          <Store />
          Browse skills
        </Button>
      </div>
      {creating && <NewSkillDialog projectId={projectId} list={list} projectSkills={local} onClose={() => setCreating(false)} />}
      {deleting && <DeleteSkillDialog projectId={projectId} skill={deleting} onClose={() => setDeleting(null)} />}
    </div>
  );
}

interface GroupProps {
  group: SkillGroup;
  openRow: (row: SkillRow, keep: boolean) => void;
  menu: (row: SkillRow) => ReturnType<typeof skillMenu>;
}

function Group({ group, openRow, menu }: GroupProps) {
  return (
    <section aria-label={group.title} className="pt-3">
      <h2 className="px-2 pb-1 text-xs text-muted-foreground">
        {group.title}
        {group.note && <span> · {group.note}</span>}
      </h2>
      {group.rows.length === 0 ? (
        <p className="px-2 py-1 text-sm text-muted-foreground">None yet.</p>
      ) : (
        <ul className="flex flex-col">
          {group.rows.map((row) => (
            <li key={row.skill.path}>
              <Row row={row} onOpen={(keep) => openRow(row, keep)} menu={() => menu(row)} />
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

interface RowProps {
  row: SkillRow;
  onOpen: (keep: boolean) => void;
  menu: () => ReturnType<typeof skillMenu>;
}

/** Name, description and folder; dimmed with the reason when agents don't get it. */
function Row({ row, onOpen, menu }: RowProps) {
  const { skill, state } = row;
  const reason = stateLabel(state);
  const facts = [skill.userOnly && `Only with /${skill.name}`, skill.hasScripts && "Has scripts"].filter(Boolean).join(" · ");
  return (
    <ContextMenuFor items={menu}>
      <div className="group flex items-start gap-1 rounded-md hover:bg-accent/50">
        <button
          type="button"
          onClick={() => onOpen(false)}
          onDoubleClick={() => onOpen(true)}
          title={skill.path}
          className="min-w-0 flex-1 px-2 py-1.5 text-left"
        >
          <span className={cn("block truncate font-medium", reason && "text-muted-foreground")}>{skill.name}</span>
          {skill.description && <span className="line-clamp-2 text-sm text-muted-foreground">{skill.description}</span>}
          <span className="block truncate font-mono text-xs text-muted-foreground">{folderLabel(skill)}</span>
          {(reason || facts) && <span className="block truncate text-xs text-muted-foreground">{[reason, facts].filter(Boolean).join(" · ")}</span>}
        </button>
        <DropdownMenuFor items={menu}>
          <Button
            size="icon-xs"
            variant="ghost"
            aria-label={`${skill.name} actions`}
            className="mt-1.5 mr-1 text-muted-foreground opacity-0 group-hover:opacity-100 focus-visible:opacity-100 data-[state=open]:opacity-100"
          >
            <Ellipsis />
          </Button>
        </DropdownMenuFor>
      </div>
    </ContextMenuFor>
  );
}
