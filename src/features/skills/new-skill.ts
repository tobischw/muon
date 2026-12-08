// A new skill: the form's checks (the engine's, in crates/muon-harness/src/skills/scaffold.rs, have
// the last word) and what an agent is asked when it writes or changes one. Pure.
import type { SkillInfo } from "@/lib/protocol";

export type NewSkillPlace = "project" | "personal";

export interface NewSkillDraft {
  name: string;
  description: string;
  place: NewSkillPlace;
}

const MAX_NAME = 64;
const MAX_DESCRIPTION = 1024;

/** Lowercases and hyphenates what's typed, so "Release Notes" becomes `release-notes`. */
export function skillName(typed: string): string {
  return typed
    .toLowerCase()
    .replace(/[\s_]+/g, "-")
    .replace(/[^a-z0-9-]/g, "")
    .replace(/-{2,}/g, "-")
    .slice(0, MAX_NAME);
}

/** Why the draft can't be made yet, or null. `taken`: names already in that place. */
export function draftProblem(draft: NewSkillDraft, taken: readonly string[]): string | null {
  const name = draft.name;
  if (!name) return "Give it a name.";
  if (name.startsWith("-") || name.endsWith("-")) return "A name can't start or end with a hyphen.";
  if (taken.includes(name)) return `There's already a skill named ${name} there.`;
  const description = draft.description.trim();
  if (!description) return "Say what it does and when agents should use it.";
  if (description.length > MAX_DESCRIPTION) return `Keep the description under ${MAX_DESCRIPTION} characters.`;
  return null;
}

/** The folder a new skill goes in, as people know it. */
export function newSkillFolder(place: NewSkillPlace, name: string): string {
  return place === "project" ? `.muon/skills/${name || "…"}` : `~/.muon/skills/${name || "…"}`;
}

/**
 * The first message of a thread that writes the skill. A project skill is written on the thread's
 * branch and reaches the project when it's merged; a personal one goes to `~/.muon/skills`, which
 * agents write with a shell command Muon asks about first.
 */
export function writeSkillPrompt(draft: NewSkillDraft): string {
  const description = draft.description.trim();
  const where =
    draft.place === "project"
      ? `in this project, at \`.muon/skills/${draft.name}/SKILL.md\`. Commit it when it's done.`
      : `for me personally, at \`~/.muon/skills/${draft.name}/SKILL.md\` (outside the project, so write it with a shell command).`;
  return [
    `Write a new skill named \`${draft.name}\` ${where}`,
    "",
    `What it's for: ${description}`,
    "",
    "Use the SKILL.md format: frontmatter with `name` and a `description` that says what the skill does and when to use it, then the steps an agent follows. Put longer references or scripts in files next to SKILL.md and mention them in it. Ask me if what the skill should do isn't clear.",
  ].join("\n");
}

/** What the new-thread composer starts with when someone asks an agent to change a skill. */
export function changeSkillPrompt(skill: SkillInfo, folder: string): string {
  return `Change the \`${skill.name}\` skill (${folder}/SKILL.md): `;
}
