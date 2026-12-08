// A skill's menu in the Skills panel, from its "…" button or a right-click.
import { Ban, CircleCheck, FolderOpen, MessageSquarePlus, Pencil, ScrollText, Trash2 } from "lucide-react";
import type { MenuGroup } from "@/lib/menu";
import type { ProjectId } from "@/lib/protocol";
import { askAgentToChange, openSkill, openSkillInEditor, revealSkill, setSkillOff } from "./actions";
import type { SkillRow } from "./grouping";

export function skillMenu(projectId: ProjectId, row: SkillRow, onDelete: () => void): MenuGroup[] {
  const { skill, state, local, toggles } = row;
  const off = state.kind === "off" ? state.where : null;
  const editable = local && skill.origin !== "extension";
  return [
    [local && { label: "Open", icon: ScrollText, onSelect: () => openSkill(projectId, skill, { keep: true }) }],
    toggles
      ? [
          off && { label: "Turn on", icon: CircleCheck, onSelect: () => void setSkillOff(projectId, skill, null) },
          off !== "project" && { label: "Turn off in this project", icon: Ban, onSelect: () => void setSkillOff(projectId, skill, "project") },
          off !== "everywhere" && { label: "Turn off everywhere", icon: Ban, onSelect: () => void setSkillOff(projectId, skill, "everywhere") },
        ]
      : [],
    [
      editable && { label: "Open in editor", icon: Pencil, onSelect: () => openSkillInEditor(projectId, skill) },
      editable && { label: "Ask an agent to change it", icon: MessageSquarePlus, onSelect: () => askAgentToChange(projectId, skill) },
      local && { label: "Reveal in Finder", icon: FolderOpen, onSelect: () => revealSkill(skill) },
    ],
    [row.deletes && { label: "Delete…", icon: Trash2, destructive: true, onSelect: onDelete }],
  ];
}
