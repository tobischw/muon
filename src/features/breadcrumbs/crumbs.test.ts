import { describe, expect, it } from "vitest";
import { crumbs, folderEntries } from "./crumbs";

describe("crumbs", () => {
  it("gives each segment its own path and the folder that holds it", () => {
    expect(crumbs("src/lib/api.ts")).toEqual([
      { name: "src", path: "src", parent: "" },
      { name: "lib", path: "src/lib", parent: "src" },
      { name: "api.ts", path: "src/lib/api.ts", parent: "src/lib" },
    ]);
  });

  it("gives a file at the root one crumb", () => {
    expect(crumbs("README.md")).toEqual([{ name: "README.md", path: "README.md", parent: "" }]);
  });

  it("ignores empty segments", () => {
    expect(crumbs("shots//home.png").map((c) => c.name)).toEqual(["shots", "home.png"]);
  });
});

describe("folderEntries", () => {
  const files = ["README.md", "src/main.ts", "src/lib/api.ts", "src/lib/utils.ts", "src/App.tsx", "srcmap.json"];

  it("lists the root's folders first, then its files", () => {
    expect(folderEntries(files, "")).toEqual([
      { name: "src", path: "src", folder: true },
      { name: "README.md", path: "README.md", folder: false },
      { name: "srcmap.json", path: "srcmap.json", folder: false },
    ]);
  });

  it("lists only what a folder holds directly", () => {
    expect(folderEntries(files, "src").map((e) => e.path)).toEqual(["src/lib", "src/App.tsx", "src/main.ts"]);
  });

  it("does not match folders that only share a prefix", () => {
    expect(folderEntries(files, "sr")).toEqual([]);
  });
});
