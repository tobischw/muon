import { describe, expect, it } from "vitest";
import { ancestors, buildTree, visibleRows } from "./build-tree";

describe("buildTree", () => {
  const tree = buildTree(["src/b.ts", "README.md", "src/lib/a.ts", "src/a.ts"]);

  it("nests folders first, sorted by name", () => {
    expect(tree.map((n) => n.name)).toEqual(["src", "README.md"]);
    expect(tree[0].children!.map((n) => n.name)).toEqual(["lib", "a.ts", "b.ts"]);
  });

  it("lists only rows under expanded folders", () => {
    const rows = visibleRows(tree, new Set(["src"]));
    expect(rows.map((r) => [r.node.path, r.depth])).toEqual([
      ["src", 0],
      ["src/lib", 1],
      ["src/a.ts", 1],
      ["src/b.ts", 1],
      ["README.md", 0],
    ]);
  });

  it("finds the folders above a path", () => {
    expect(ancestors("src/lib/a.ts")).toEqual(["src", "src/lib"]);
  });
});
