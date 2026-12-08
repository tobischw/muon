import { describe, expect, it } from "vitest";
import type { SkillInfo, SkillList } from "@/lib/protocol";
import {
  MAX_SHOWN,
  insertPrompt,
  insertSkill,
  matchSkills,
  menuKey,
  moveActive,
  offeredSkills,
  slashQuery,
  skillOption,
  sourceLabel,
  splitSkillTokens,
} from "./slash";

function skill(name: string, description = "", more: Partial<SkillInfo> = {}): SkillInfo {
  return {
    name,
    description,
    origin: "project",
    folder: ".muon/skills",
    path: `/work/app/.muon/skills/${name}/SKILL.md`,
    hasScripts: false,
    userOnly: false,
    slash: true,
    ...more,
  };
}

const list = (skills: SkillInfo[], shared = false): SkillList => ({ skills, shared, personalFolder: "/Users/me/.muon/skills" });
const names = (skills: SkillInfo[]) => skills.map((s) => s.name);

describe("offeredSkills", () => {
  it("offers the skills agents get that people may start, people-only ones included", () => {
    const skills = [
      skill("review"),
      skill("review", "", { origin: "personal", shadowedBy: "/work/app/.muon/skills/review/SKILL.md" }),
      skill("deploy", "", { disabled: "project" }),
      skill("lint", "", { slash: false }),
      skill("ship", "", { userOnly: true }),
    ];
    expect(names(offeredSkills(list(skills)))).toEqual(["review", "ship"]);
    expect(offeredSkills(null)).toEqual([]);
  });

  it("leaves personal skills out of a shared project, whose turns don't use them", () => {
    const skills = [skill("review"), skill("notes", "", { origin: "personal", folder: "~/.muon/skills" })];
    expect(names(offeredSkills(list(skills, true)))).toEqual(["review"]);
    expect(names(offeredSkills(list(skills)))).toEqual(["review", "notes"]);
  });
});

describe("slashQuery", () => {
  const at = (text: string) => slashQuery(text, text.length);

  it("opens for a / that starts its line, after spaces or tabs", () => {
    expect(at("/")).toEqual({ start: 0, query: "" });
    expect(at("/rev")).toEqual({ start: 0, query: "rev" });
    expect(at("Fix this\n  /kit:rev")).toEqual({ start: 11, query: "kit:rev" });
    expect(at("\t/a")).toEqual({ start: 1, query: "a" });
  });

  it("never opens for paths or a / in the middle of a line", () => {
    for (const text of ["a/b", "see /Users", "/Users/me/", "/Users/", "./x", "~/x", "/review now", "x /", "/revé"]) {
      expect(at(text), text).toBeNull();
    }
  });

  it("reads only up to the caret", () => {
    expect(slashQuery("/review the code", 4)).toEqual({ start: 0, query: "rev" });
    expect(slashQuery("/review the code", 10)).toBeNull();
  });
});

describe("matchSkills", () => {
  const skills = [
    skill("release-notes", "Write release notes from merged pull requests"),
    skill("review", "Review a diff for bugs"),
    skill("kit:review", "The kit's review", { origin: "extension", folder: "Kit" }),
    skill("deploy", "Ship to production after review"),
    skill("write-tests", "Add tests for changed code"),
  ];

  it("ranks the exact name, then prefixes, then name words, letters in order, then descriptions", () => {
    expect(names(matchSkills(skills, "review"))).toEqual(["review", "kit:review", "deploy"]);
    expect(names(matchSkills(skills, "re"))).toEqual(["release-notes", "review", "kit:review", "write-tests", "deploy"]);
    expect(names(matchSkills(skills, "tests"))).toEqual(["write-tests"]);
    expect(names(matchSkills(skills, "rnts"))).toEqual(["release-notes"]);
    expect(names(matchSkills(skills, "bugs"))).toEqual(["review"]);
    expect(names(matchSkills(skills, "roduct"))).toEqual(["deploy"]);
    expect(matchSkills(skills, "zzz")).toEqual([]);
  });

  it("ignores case and lists everything by name for an empty query, up to a limit", () => {
    expect(names(matchSkills(skills, "REV"))[0]).toBe("review");
    expect(names(matchSkills(skills, ""))).toEqual(["deploy", "kit:review", "release-notes", "review", "write-tests"]);
    const many = Array.from({ length: 20 }, (_, i) => skill(`s${String(i).padStart(2, "0")}`));
    expect(matchSkills(many, "")).toHaveLength(MAX_SHOWN);
  });
});

describe("sourceLabel", () => {
  it("names the project, the user's own, or the extension", () => {
    expect(sourceLabel(skill("a"))).toBe("Project");
    expect(sourceLabel(skill("a", "", { origin: "personal", folder: "~/.claude/skills" }))).toBe("Personal");
    expect(sourceLabel(skill("a", "", { origin: "extension", folder: "Review kit", extensionId: "acme.kit" }))).toBe("Review kit");
  });
});

describe("menu keys", () => {
  it("moves with the arrows, wrapping, picks with Enter or Tab and closes with Escape", () => {
    expect(["ArrowDown", "ArrowUp", "Enter", "Tab", "Escape", "a"].map(menuKey)).toEqual(["next", "previous", "pick", "pick", "dismiss", null]);
    expect(moveActive(0, 1, 3)).toBe(1);
    expect(moveActive(2, 1, 3)).toBe(0);
    expect(moveActive(0, -1, 3)).toBe(2);
    expect(moveActive(0, 1, 0)).toBe(0);
  });
});

describe("prompt commands under /", () => {
  it("rank with skills by name and description", () => {
    const rows = [skillOption(skill("review", "Review a diff")), { kind: "command" as const, name: "standup", description: "Write my standup", hint: null, source: "Team kit", text: "Summarize" }];
    expect(matchSkills(rows, "st").map((r) => r.name)).toEqual(["standup"]);
    expect(matchSkills(rows, "").map((r) => r.name)).toEqual(["review", "standup"]);
  });

  it("put their prompt in place of the /name being typed", () => {
    expect(insertPrompt("/stan", 0, 5, "Write my standup.")).toEqual({ text: "Write my standup.", caret: 17 });
    expect(insertPrompt("Context\n/st and more", 8, 11, "Write it.")).toEqual({ text: "Context\nWrite it. and more", caret: 17 });
  });
});

describe("insertSkill", () => {
  it("puts /name and a space in place of the query, caret after it", () => {
    expect(insertSkill("/rev", 0, 4, "review")).toEqual({ text: "/review ", caret: 8 });
    expect(insertSkill("Fix\n/re", 4, 7, "release-notes")).toEqual({ text: "Fix\n/release-notes ", caret: 19 });
  });

  it("replaces the rest of the name after the caret, and keeps one space before what follows", () => {
    expect(insertSkill("/revi the code", 0, 3, "review")).toEqual({ text: "/review the code", caret: 8 });
    expect(insertSkill("/ the code", 0, 1, "review")).toEqual({ text: "/review the code", caret: 8 });
  });
});

describe("splitSkillTokens", () => {
  const known = new Set(["review", "kit:review"]);

  it("marks /name at the start of a line when it names a skill", () => {
    expect(splitSkillTokens("/review the auth module", known)).toEqual([
      { text: "/review", skill: "review" },
      { text: " the auth module", skill: null },
    ]);
    expect(splitSkillTokens("Please\n  /kit:review\nthanks", known)).toEqual([
      { text: "Please\n  ", skill: null },
      { text: "/kit:review", skill: "kit:review" },
      { text: "\nthanks", skill: null },
    ]);
  });

  it("leaves paths, other names and mid-line slashes alone", () => {
    for (const text of ["/tmp is full", "look at /review", "/reviewer x", "/review/x", "a/review"]) {
      expect(splitSkillTokens(text, known), text).toEqual([{ text, skill: null }]);
    }
  });

  it("marks a token at the start only when the text starts a line", () => {
    expect(splitSkillTokens("/review", known, false)).toEqual([{ text: "/review", skill: null }]);
    expect(splitSkillTokens("x\n/review", known, false)).toEqual([
      { text: "x\n", skill: null },
      { text: "/review", skill: "review" },
    ]);
  });
});
