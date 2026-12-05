import { describe, expect, it } from "vitest";
import { patchRows } from "./patch-rows";

describe("patchRows", () => {
  it("shows a new file as all additions", () => {
    expect(patchRows({ path: "a.txt", before: "", after: "one\ntwo\n" })).toEqual([
      { kind: "add", text: "one" },
      { kind: "add", text: "two" },
    ]);
  });

  it("keeps context around a change", () => {
    expect(patchRows({ path: "a.txt", before: "a\nb\nc\n", after: "a\nB\nc\n" })).toEqual([
      { kind: "ctx", text: "a" },
      { kind: "del", text: "b" },
      { kind: "add", text: "B" },
      { kind: "ctx", text: "c" },
    ]);
  });

  it("separates distant hunks with a gap", () => {
    const before = Array.from({ length: 20 }, (_, i) => `line ${i}`).join("\n") + "\n";
    const after = before.replace("line 1\n", "line one\n").replace("line 18\n", "line eighteen\n");
    const rows = patchRows({ path: "a.txt", before, after }, 1);
    expect(rows.filter((r) => r.kind === "gap")).toHaveLength(1);
    expect(rows.filter((r) => r.kind === "add").map((r) => "text" in r && r.text)).toEqual(["line one", "line eighteen"]);
  });
});
