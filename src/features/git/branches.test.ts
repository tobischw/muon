import { describe, expect, it } from "vitest";
import type { GitBranch } from "@/lib/protocol";
import { aheadBehindLabel, compareTargets, groupBranches, shortSha } from "./branches";

function branch(name: string, kind: GitBranch["kind"], at: number, extra: Partial<GitBranch> = {}): GitBranch {
  return { name, kind, head: { sha: `${name}-sha`, subject: `Work on ${name}`, author: "Tess", at }, ...extra };
}

const BRANCHES = [
  branch("origin/main", "remote", 5),
  branch("topic", "local", 9),
  branch("main", "local", 5),
  branch("muon/fix-login-ab12", "thread", 7, { threadId: "t_1" }),
  branch("muon/old-cd34", "thread", 1),
  branch("origin/feature/x", "remote", 8),
];

const names = (groups: ReturnType<typeof groupBranches>) => groups.map((g) => [g.title, g.branches.map((b) => b.name)]);

describe("groupBranches", () => {
  it("puts threads first, then local and remote, the default branch first and then the newest", () => {
    expect(names(groupBranches(BRANCHES, "main"))).toEqual([
      ["Threads", ["muon/fix-login-ab12", "muon/old-cd34"]],
      ["Local", ["main", "topic"]],
      ["Remote", ["origin/feature/x", "origin/main"]],
    ]);
  });

  it("finds branches by name, last commit or thread title, and drops empty groups", () => {
    const titles: Record<string, string> = { t_1: "Fix the login redirect" };
    expect(names(groupBranches(BRANCHES, "main", "redirect", (id) => titles[id]))).toEqual([["Threads", ["muon/fix-login-ab12"]]]);
    expect(names(groupBranches(BRANCHES, "main", "work feature"))).toEqual([["Remote", ["origin/feature/x"]]]);
    expect(groupBranches(BRANCHES, "main", "nothing like it")).toEqual([]);
  });
});

describe("aheadBehindLabel", () => {
  it("says how a branch stands against the default", () => {
    expect(aheadBehindLabel({ ahead: 2, behind: 5 }, "main")).toEqual({ text: "↑2 ↓5", title: "2 commits ahead of main, 5 behind" });
    expect(aheadBehindLabel({ ahead: 1, behind: 0 }, "main")).toEqual({ text: "↑1", title: "1 commit ahead of main" });
    expect(aheadBehindLabel({ ahead: 0, behind: 3 }, "origin/main")).toEqual({ text: "↓3", title: "3 commits behind origin/main" });
    expect(aheadBehindLabel({ ahead: 0, behind: 0 }, "main")).toEqual({ text: "", title: "Even with main" });
  });

  it("says nothing when it isn't known", () => {
    expect(aheadBehindLabel({}, "main")).toBeNull();
    expect(aheadBehindLabel({ ahead: 1, behind: 0 }, null)).toBeNull();
  });
});

describe("compareTargets", () => {
  it("offers every other branch, the default first", () => {
    expect(compareTargets(BRANCHES, "topic", "main")).toEqual(["main", "origin/main", "muon/fix-login-ab12", "muon/old-cd34", "origin/feature/x"]);
  });
});

it("shortens commit ids as git does", () => {
  expect(shortSha("0123456789abcdef")).toBe("0123456");
});
