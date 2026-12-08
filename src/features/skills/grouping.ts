// The Skills panel's groups: This project, Personal, then each extension, with what each row can
// do and why a skill isn't used. Pure.
import type { SkillInfo, SkillList, SkillOrigin } from "@/lib/protocol";

/** Whether agents get a skill, and if not, why. */
export type SkillState =
  | { kind: "on" }
  | { kind: "off"; where: "project" | "everywhere" }
  /** Another skill of the same name wins: `by` names where that one is. */
  | { kind: "overridden"; by: string }
  /** A personal skill in a shared project, whose turns use nobody's own skills. */
  | { kind: "unused" };

export interface SkillRow {
  skill: SkillInfo;
  state: SkillState;
  /** Its files are on this computer: not the host's, in a project someone else shares. */
  local: boolean;
  /** It can be turned on or off here. */
  toggles: boolean;
  /** Its folder can be deleted: a project or personal skill on this computer. */
  deletes: boolean;
}

export interface SkillGroup {
  key: string;
  title: string;
  /** Said under the title, e.g. that personal skills aren't used in shared turns. */
  note: string | null;
  rows: SkillRow[];
}

const ORIGIN_TITLES: Record<Exclude<SkillOrigin, "extension">, string> = { project: "This project", personal: "Personal" };

export const UNUSED_IN_SHARED = "Not used in shared turns";

/**
 * The list in groups, in precedence order: the project's, the user's, then each extension's by
 * name. With a query, only skills whose name, description or folder holds every word of it.
 * Groups with no rows are left out, except This project and Personal when nothing is searched,
 * so there's always somewhere to add one.
 */
export function groupSkills(list: SkillList, query = ""): SkillGroup[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const matches = (skill: SkillInfo) => {
    const text = `${skill.name} ${skill.description} ${skill.folder}`.toLowerCase();
    return words.every((word) => text.includes(word));
  };
  const ownProject = list.projectFolder !== undefined;
  const row = (skill: SkillInfo): SkillRow => {
    const state = stateOf(skill, list);
    const local = ownProject || skill.origin === "personal";
    return {
      skill,
      state,
      local,
      toggles: ownProject && state.kind !== "overridden" && state.kind !== "unused",
      deletes: local && skill.origin !== "extension",
    };
  };

  const groups: SkillGroup[] = [];
  for (const origin of ["project", "personal"] as const) {
    const rows = list.skills.filter((s) => s.origin === origin && matches(s)).map(row);
    const note = origin === "personal" && list.shared ? UNUSED_IN_SHARED : null;
    if (rows.length > 0 || words.length === 0) groups.push({ key: origin, title: ORIGIN_TITLES[origin], note, rows });
  }
  const byExtension = new Map<string, SkillInfo[]>();
  for (const skill of list.skills.filter((s) => s.origin === "extension" && matches(s))) {
    const key = skill.extensionId ?? skill.folder;
    byExtension.set(key, [...(byExtension.get(key) ?? []), skill]);
  }
  const extensions = [...byExtension.entries()]
    .map(([id, skills]): SkillGroup => ({ key: `extension:${id}`, title: skills[0].folder, note: null, rows: skills.map(row) }))
    .sort((a, b) => a.title.localeCompare(b.title));
  return [...groups, ...extensions];
}

function stateOf(skill: SkillInfo, list: SkillList): SkillState {
  if (skill.origin === "personal" && list.shared) return { kind: "unused" };
  if (skill.shadowedBy) {
    const winner = list.skills.find((s) => s.path === skill.shadowedBy);
    return { kind: "overridden", by: winner ? placeOf(winner) : "another skill" };
  }
  if (skill.disabled) return { kind: "off", where: skill.disabled };
  return { kind: "on" };
}

/** Where a skill is, for "Overridden by …": "this project", "your personal skills", or the extension. */
export function placeOf(skill: SkillInfo): string {
  switch (skill.origin) {
    case "project":
      return `this project (${skill.folder})`;
    case "personal":
      return `your personal skills (${skill.folder})`;
    case "extension":
      return skill.folder;
  }
}

/** The short line under a skill that isn't used, or null when agents get it. */
export function stateLabel(state: SkillState): string | null {
  switch (state.kind) {
    case "on":
      return null;
    case "off":
      return state.where === "project" ? "Off in this project" : "Off everywhere";
    case "overridden":
      return `Overridden by ${state.by}`;
    case "unused":
      return UNUSED_IN_SHARED;
  }
}

/** Its folder as people know it, e.g. `.muon/skills/release-notes` or `~/.claude/skills/deploy`. */
export function folderLabel(skill: SkillInfo): string {
  if (skill.origin === "extension") return skill.folder;
  const parts = skill.path.split("/");
  const dir = parts.at(-2) ?? skill.name;
  return `${skill.folder}/${dir}`;
}
