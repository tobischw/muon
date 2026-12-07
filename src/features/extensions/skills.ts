// The skills a marketplace entry adds, as the source lists them for its offered version
// (marketplace protocol §3.3 `skills`), so people see them before installing. Pure.
import type { SkillContribution } from "@/lib/protocol";

/** A row's skills line, "Skills: a, b, c", with one "name: description" per line for its tooltip; null without skills. */
export function skillsLine(skills: readonly SkillContribution[] | undefined): { text: string; title: string } | null {
  if (!skills || skills.length === 0) return null;
  return {
    text: `${skills.length === 1 ? "Skill" : "Skills"}: ${skills.map((s) => s.name).join(", ")}`,
    title: skills.map((s) => `${s.name}: ${s.description}`).join("\n"),
  };
}
