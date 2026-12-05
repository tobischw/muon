import { describe, expect, it } from "vitest";
import { NO_FILES, isImagePath, resolveFileRef, splitFileRefs } from "./file-refs";

const files = new Set(["src/app/page.tsx", "README.md", "docs/shot.png", "LICENSE"]);

describe("splitFileRefs", () => {
  it("links known paths, keeping the surrounding text", () => {
    expect(splitFileRefs("See src/app/page.tsx:42.", files)).toEqual([
      { text: "See " },
      { text: "src/app/page.tsx:42", ref: { path: "src/app/page.tsx", line: 42 } },
      { text: "." },
    ]);
  });

  it("strips ./ and ignores a column", () => {
    expect(splitFileRefs("(./README.md:3:7)", files)).toEqual([
      { text: "(" },
      { text: "./README.md:3:7", ref: { path: "README.md", line: 3 } },
      { text: ")" },
    ]);
  });

  it("leaves unknown paths and bare words alone", () => {
    expect(splitFileRefs("src/missing.ts and LICENSE", files)).toEqual([{ text: "src/missing.ts and LICENSE" }]);
  });
});

describe("resolveFileRef", () => {
  it("resolves a token that is exactly one file", () => {
    expect(resolveFileRef("src/app/page.tsx", files)).toEqual({ path: "src/app/page.tsx" });
    expect(resolveFileRef("README.md:10", files)).toEqual({ path: "README.md", line: 10 });
  });

  it("rejects tokens with extra text", () => {
    expect(resolveFileRef("open README.md", files)).toBeNull();
  });
});

describe("isImagePath", () => {
  it("recognizes image extensions", () => {
    expect(isImagePath("docs/shot.png")).toBe(true);
    expect(isImagePath("a/b.JPEG")).toBe(true);
    expect(isImagePath("README.md")).toBe(false);
  });
});

describe("artifact references", () => {
  it("links artifact paths without the worktree knowing them", () => {
    expect(splitFileRefs("Wrote artifact:shots/home.png.", NO_FILES)).toEqual([
      { text: "Wrote " },
      { text: "artifact:shots/home.png", ref: { path: "artifact:shots/home.png" } },
      { text: "." },
    ]);
  });

  it("keeps a line suffix apart from the artifact prefix", () => {
    expect(resolveFileRef("artifact:plan.md:12", NO_FILES)).toEqual({ path: "artifact:plan.md", line: 12 });
  });

  it("ignores the bare word followed by a colon", () => {
    expect(splitFileRefs("artifact: a note", NO_FILES)).toEqual([{ text: "artifact: a note" }]);
  });
});
