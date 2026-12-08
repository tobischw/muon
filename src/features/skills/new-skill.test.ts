import { describe, expect, it } from "vitest";
import type { SkillInfo } from "@/lib/protocol";
import { changeSkillPrompt, draftProblem, newSkillFolder, skillName, writeSkillPrompt } from "./new-skill";

describe("skillName", () => {
  it("turns what's typed into a folder-safe name", () => {
    expect(skillName("Release Notes")).toBe("release-notes");
    expect(skillName("fix_issue  now!")).toBe("fix-issue-now");
    expect(skillName("ä-b")).toBe("-b");
    expect(skillName("x".repeat(80))).toHaveLength(64);
  });
});

describe("draftProblem", () => {
  const draft = { name: "release-notes", description: "Write release notes", place: "project" as const };

  it("accepts a named, described skill", () => {
    expect(draftProblem(draft, [])).toBeNull();
  });

  it("says what's missing or wrong", () => {
    expect(draftProblem({ ...draft, name: "" }, [])).toBe("Give it a name.");
    expect(draftProblem({ ...draft, name: "-x" }, [])).toMatch(/hyphen/);
    expect(draftProblem({ ...draft, description: "  " }, [])).toMatch(/what it does/);
    expect(draftProblem({ ...draft, description: "x".repeat(1025) }, [])).toMatch(/1024/);
    expect(draftProblem(draft, ["release-notes"])).toBe("There's already a skill named release-notes there.");
  });
});

describe("prompts", () => {
  it("asks for a project skill on the thread's branch and a personal one in ~/.muon/skills", () => {
    const project = writeSkillPrompt({ name: "deploy", description: " Ship to fly ", place: "project" });
    expect(project).toContain("`.muon/skills/deploy/SKILL.md`");
    expect(project).toContain("Commit it");
    expect(project).toContain("What it's for: Ship to fly");
    const personal = writeSkillPrompt({ name: "deploy", description: "Ship", place: "personal" });
    expect(personal).toContain("`~/.muon/skills/deploy/SKILL.md`");
    expect(personal).not.toContain("Commit it");
  });

  it("starts a change request the user finishes", () => {
    const skill = { name: "deploy" } as SkillInfo;
    expect(changeSkillPrompt(skill, ".muon/skills/deploy")).toBe("Change the `deploy` skill (.muon/skills/deploy/SKILL.md): ");
  });

  it("shows where a new skill goes", () => {
    expect(newSkillFolder("project", "deploy")).toBe(".muon/skills/deploy");
    expect(newSkillFolder("personal", "")).toBe("~/.muon/skills/…");
  });
});
