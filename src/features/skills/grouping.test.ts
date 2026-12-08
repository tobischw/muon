import { describe, expect, it } from "vitest";
import type { SkillInfo, SkillList } from "@/lib/protocol";
import { folderLabel, groupSkills, stateLabel } from "./grouping";

const skill = (name: string, over: Partial<SkillInfo> = {}): SkillInfo => ({
  name,
  description: `${name} things`,
  origin: "project",
  folder: ".muon/skills",
  path: `/work/app/.muon/skills/${name}/SKILL.md`,
  hasScripts: false,
  userOnly: false,
  slash: true,
  ...over,
});

const personal = (name: string, over: Partial<SkillInfo> = {}) =>
  skill(name, { origin: "personal", folder: "~/.muon/skills", path: `/Users/me/.muon/skills/${name}/SKILL.md`, ...over });

const fromExtension = (name: string, extensionId: string, title: string, over: Partial<SkillInfo> = {}) =>
  skill(name, { origin: "extension", extensionId, folder: title, path: `/ext/${extensionId}/skills/${name}/SKILL.md`, ...over });

const list = (skills: SkillInfo[], over: Partial<SkillList> = {}): SkillList => ({
  skills,
  shared: false,
  projectFolder: "/work/app/.muon/skills",
  personalFolder: "/Users/me/.muon/skills",
  ...over,
});

describe("groupSkills", () => {
  it("groups by where skills come from, extensions by name", () => {
    const groups = groupSkills(
      list([skill("review"), personal("notes"), fromExtension("web-ui", "muon.building", "Building"), fromExtension("pr", "acme.kit", "Acme kit")]),
    );
    expect(groups.map((g) => g.title)).toEqual(["This project", "Personal", "Acme kit", "Building"]);
    expect(groups[2].rows.map((r) => r.skill.name)).toEqual(["pr"]);
  });

  it("keeps This project and Personal while nothing is searched, so there's somewhere to add one", () => {
    expect(groupSkills(list([])).map((g) => g.title)).toEqual(["This project", "Personal"]);
    expect(groupSkills(list([skill("review")]), "nothing")).toEqual([]);
  });

  it("searches names, descriptions and folders, every word", () => {
    const skills = [skill("review", { description: "Review a diff" }), personal("deploy", { description: "Ship to fly" })];
    const names = (query: string) => groupSkills(list(skills), query).flatMap((g) => g.rows.map((r) => r.skill.name));
    expect(names("REVIEW")).toEqual(["review"]);
    expect(names("ship fly")).toEqual(["deploy"]);
    expect(names("~/.muon")).toEqual(["deploy"]);
    expect(names("ship review")).toEqual([]);
  });

  it("says which skill wins a name clash", () => {
    const winner = skill("review");
    const loser = personal("review", { shadowedBy: winner.path });
    const bundled = fromExtension("web-ui", "muon.building", "Building", { shadowedBy: "/Users/me/.muon/skills/web-ui/SKILL.md" });
    const mine = personal("web-ui");
    const rows = groupSkills(list([winner, loser, mine, bundled])).flatMap((g) => g.rows);
    const state = (s: SkillInfo) => rows.find((r) => r.skill === s)!.state;
    expect(state(winner)).toEqual({ kind: "on" });
    expect(stateLabel(state(loser))).toBe("Overridden by this project (.muon/skills)");
    expect(stateLabel(state(bundled))).toBe("Overridden by your personal skills (~/.muon/skills)");
    // A skill that loses can't be turned on: the winner is used either way.
    expect(rows.find((r) => r.skill === loser)!.toggles).toBe(false);
  });

  it("marks skills that are turned off, here or everywhere", () => {
    const rows = groupSkills(list([skill("a", { disabled: "project" }), personal("b", { disabled: "everywhere" })])).flatMap((g) => g.rows);
    expect(rows.map((r) => stateLabel(r.state))).toEqual(["Off in this project", "Off everywhere"]);
    expect(rows.every((r) => r.toggles)).toBe(true);
  });

  it("shows personal skills of a shared project as not used in its turns", () => {
    const groups = groupSkills(list([skill("review"), personal("notes")], { shared: true }));
    const personalGroup = groups.find((g) => g.key === "personal")!;
    expect(personalGroup.note).toBe("Not used in shared turns");
    expect(stateLabel(personalGroup.rows[0].state)).toBe("Not used in shared turns");
    expect(personalGroup.rows[0].toggles).toBe(false);
    expect(personalGroup.rows[0].deletes).toBe(true);
  });

  it("leaves a joined project's own skills to its host", () => {
    const joined = list([skill("review"), personal("notes"), fromExtension("pr", "acme.kit", "Acme kit")], { shared: true, projectFolder: undefined });
    const rows = groupSkills(joined).flatMap((g) => g.rows);
    expect(rows.map((r) => [r.skill.name, r.local, r.toggles, r.deletes])).toEqual([
      ["review", false, false, false],
      ["notes", true, false, true],
      ["pr", false, false, false],
    ]);
  });

  it("never deletes an extension's skills", () => {
    const rows = groupSkills(list([fromExtension("pr", "acme.kit", "Acme kit")])).flatMap((g) => g.rows);
    expect(rows[0]).toMatchObject({ toggles: true, deletes: false });
  });
});

describe("folderLabel", () => {
  it("names the skill's own folder", () => {
    expect(folderLabel(skill("review"))).toBe(".muon/skills/review");
    expect(folderLabel(personal("notes", { folder: "~/.claude/skills", path: "/Users/me/.claude/skills/my-notes/SKILL.md" }))).toBe(
      "~/.claude/skills/my-notes",
    );
    expect(folderLabel(fromExtension("pr", "acme.kit", "Acme kit"))).toBe("Acme kit");
  });
});
