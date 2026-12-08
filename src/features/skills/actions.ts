// What the Skills panel does: open, make, turn on or off, change and delete skills. Failures show
// as toasts.
import { toast } from "sonner";
import { newThreadKey } from "@/features/chat/attachments/store";
import { useDrafts } from "@/features/chat/drafts-store";
import { newThreadOptions } from "@/features/project/default-model";
import { openNewThread, openPanel, openProjectThread } from "@/features/workspace/open";
import { api } from "@/lib/api";
import { revealInFinder } from "@/lib/os";
import type { ProjectId, SkillDisabled, SkillInfo } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { folderLabel } from "./grouping";
import { changeSkillPrompt, writeSkillPrompt, type NewSkillDraft } from "./new-skill";
import { refreshSkills } from "./store";

/** Shows the skill's SKILL.md, as a preview tab until kept. */
export function openSkill(projectId: ProjectId, skill: SkillInfo, options: { keep?: boolean } = {}): void {
  openPanel({ kind: "skill", projectId, path: skill.path, name: skill.name }, { keep: options.keep });
}

export async function setSkillOff(projectId: ProjectId, skill: SkillInfo, where: SkillDisabled | null): Promise<void> {
  try {
    await api.setSkillDisabled(projectId, skill.name, where);
    await refreshSkills(projectId);
  } catch (err) {
    toast.error(`Couldn't turn ${skill.name} ${where ? "off" : "on"}`, { description: String(err) });
  }
}

/** Writes the new skill's SKILL.md and opens it; false when it couldn't. */
export async function createSkill(projectId: ProjectId, draft: NewSkillDraft): Promise<boolean> {
  try {
    const skill = await api.createSkill(projectId, draft.place, draft.name, draft.description);
    await refreshSkills(projectId);
    openSkill(projectId, skill, { keep: true });
    return true;
  } catch (err) {
    toast.error(`Couldn't make ${draft.name}`, { description: String(err) });
    return false;
  }
}

/** Starts a thread in the project that writes the skill, and shows it; false when it couldn't. */
export async function askAgentToWrite(projectId: ProjectId, draft: NewSkillDraft): Promise<boolean> {
  const { settings, projects, models } = useWorkspace.getState();
  if (!settings) return false;
  const options = newThreadOptions(settings.defaults, projects.find((p) => p.id === projectId), models);
  try {
    const threadId = await api.createThread(projectId, writeSkillPrompt(draft), options);
    openProjectThread(projectId, threadId);
    return true;
  } catch (err) {
    toast.error(`Couldn't start a thread for ${draft.name}`, { description: String(err) });
    return false;
  }
}

/** Opens the project's new-thread composer with a request to change the skill, to finish and send. */
export function askAgentToChange(projectId: ProjectId, skill: SkillInfo): void {
  useDrafts.getState().restore(newThreadKey(projectId), changeSkillPrompt(skill, folderLabel(skill)));
  openNewThread();
}

export function openSkillInEditor(projectId: ProjectId, skill: SkillInfo): void {
  api.openSkillFile(projectId, skill.path).catch((err: unknown) => toast.error(`Couldn't open ${skill.name}`, { description: String(err) }));
}

export function revealSkill(skill: SkillInfo): void {
  revealInFinder(skill.path);
}

/** Deletes the skill's folder; false when it couldn't. */
export async function deleteSkill(projectId: ProjectId, skill: SkillInfo): Promise<boolean> {
  try {
    await api.deleteSkill(projectId, skill.path);
    await refreshSkills(projectId);
    return true;
  } catch (err) {
    toast.error(`Couldn't delete ${skill.name}`, { description: String(err) });
    return false;
  }
}
