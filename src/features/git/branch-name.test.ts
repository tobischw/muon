import { describe, expect, it } from "vitest";
import { branchNameProblem, slugify, suggestBranchName, takenNames } from "./branch-name";

describe("suggestBranchName", () => {
  it("names a thread's branch after its title", () => {
    expect(suggestBranchName("Fix login redirect")).toBe("feature/fix-login-redirect");
    expect(suggestBranchName("  Résumé upload: handle “big” files!  ")).toBe("feature/resume-upload-handle-big-files");
    expect(suggestBranchName("")).toBe("feature/thread");
  });

  it("keeps long titles short, at a word", () => {
    const name = suggestBranchName("Make the settings page remember which category was open last time and scroll to it");
    expect(name).toBe("feature/make-the-settings-page-remember-which-category");
    expect(slugify("x".repeat(60))).toHaveLength(48);
  });

  it("steps past names already taken, here or on a remote", () => {
    const taken = takenNames(["main", "origin/feature/fix-login", "feature/fix-login-2"]);
    expect(suggestBranchName("Fix login", taken)).toBe("feature/fix-login-3");
  });
});

describe("branchNameProblem", () => {
  it("accepts ordinary names", () => {
    for (const name of ["feature/fix-login", "fix-123", "user/tess/try.this"]) expect(branchNameProblem(name), name).toBeNull();
  });

  it("refuses what git or Muon wouldn't take", () => {
    expect(branchNameProblem(" ")).toBe("Name the branch.");
    expect(branchNameProblem("muon/x")).toBe("Branches under muon/ are Muon's own.");
    expect(branchNameProblem("has space")).toBe("Branch names can't have spaces.");
    for (const name of ["-f", "HEAD", "a..b", "x.lock", "a/.b", "a:b", "end/", "dot.", "a@{1}", "a//b"]) {
      expect(branchNameProblem(name), name).not.toBeNull();
    }
  });
});
