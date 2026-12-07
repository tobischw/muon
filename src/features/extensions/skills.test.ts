import { describe, expect, it } from "vitest";
import { skillsLine } from "./skills";

const release = { name: "changelog-entry", description: "Add the branch's changes to CHANGELOG.md." };
const bump = { name: "bump-version", description: "Bump the version." };

describe("skillsLine", () => {
  it("names the skills, with their descriptions for the tooltip", () => {
    expect(skillsLine([bump, release])).toEqual({
      text: "Skills: bump-version, changelog-entry",
      title: "bump-version: Bump the version.\nchangelog-entry: Add the branch's changes to CHANGELOG.md.",
    });
    expect(skillsLine([bump])?.text).toBe("Skill: bump-version");
  });

  it("is absent without skills", () => {
    expect(skillsLine([])).toBeNull();
    expect(skillsLine(undefined)).toBeNull();
  });
});
