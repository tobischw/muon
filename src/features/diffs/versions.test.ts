import { describe, expect, it } from "vitest";
import { fencedDiffs, patchVersions, unifiedDiffVersions } from "./versions";

describe("patchVersions", () => {
  it("shows an edit in the whole file when its new text is still there once", () => {
    const current = "a\nB\nc\nlater\n";
    const versions = patchVersions({ path: "x.ts", before: "b\n", after: "B\n" }, current);
    expect(versions).toEqual({ path: "x.ts", original: "a\nb\nc\nlater\n", modified: current });
  });

  it("treats a new file as empty before", () => {
    const versions = patchVersions({ path: "x.ts", before: "", after: "hi\n" }, "hi\n");
    expect(versions).toEqual({ path: "x.ts", original: "", modified: "hi\n" });
  });

  it("falls back to the edited text when the file moved on or is gone", () => {
    const patch = { path: "x.ts", before: "old", after: "new" };
    expect(patchVersions(patch, "rewritten")).toEqual({ path: "x.ts", original: "old", modified: "new" });
    expect(patchVersions(patch, "new and new")).toEqual({ path: "x.ts", original: "old", modified: "new" });
    expect(patchVersions(patch, null)).toEqual({ path: "x.ts", original: "old", modified: "new" });
    expect(patchVersions({ ...patch, after: "" }, "anything")).toEqual({ path: "x.ts", original: "old", modified: "" });
  });
});

describe("fencedDiffs", () => {
  it("finds diff and patch blocks, not other code", () => {
    const text = "Here:\n```diff\n-a\n+b\n```\n\n```ts\nconst a = 1;\n```\n\n~~~patch\n+c\n~~~\n";
    expect(fencedDiffs(text)).toEqual(["-a\n+b\n", "+c\n"]);
  });

  it("finds nothing in plain text", () => {
    expect(fencedDiffs("I changed `x.ts`.")).toEqual([]);
  });
});

describe("unifiedDiffVersions", () => {
  it("splits a git diff into its two sides, with the path from the header", () => {
    const diff = [
      "diff --git a/src/x.ts b/src/x.ts",
      "index 1..2 100644",
      "--- a/src/x.ts",
      "+++ b/src/x.ts",
      "@@ -1,3 +1,3 @@",
      " one",
      "-two",
      "+TWO",
      " three",
      "@@ -10,1 +10,2 @@",
      " ten",
      "+eleven",
      "\\ No newline at end of file",
    ].join("\n");
    expect(unifiedDiffVersions(diff)).toEqual({
      path: "src/x.ts",
      original: "one\ntwo\nthree\n⋯\nten\n",
      modified: "one\nTWO\nthree\n⋯\nten\neleven\n",
    });
  });

  it("works on bare +/- lines and keeps blank context lines", () => {
    expect(unifiedDiffVersions("-a\n+b\n\n c\n", "notes")).toEqual({ path: "notes", original: "a\n\nc\n", modified: "b\n\nc\n" });
  });

  it("names a deleted file from its old path", () => {
    expect(unifiedDiffVersions("--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n").path).toBe("gone.txt");
  });

  it("does not take a removed line starting with dashes for a header", () => {
    expect(unifiedDiffVersions("@@ -1 +1 @@\n--- not a header\n+x\n").original).toBe("-- not a header\n");
  });
});
