import { describe, expect, it } from "vitest";
import { changeLine, commitDraft, undoOf } from "./memory";

describe("changeLine", () => {
  it("says what happened and where", () => {
    expect(changeLine({ scope: "private", text: "Prefers tabs" })).toEqual({ label: "Remembered", entry: "Prefers tabs" });
    expect(changeLine({ scope: "shared", text: "Deploy with fly.io", previous: "Deploy with fly" })).toEqual({
      label: "Updated memory in MEMORY.md",
      entry: "Deploy with fly.io",
    });
    expect(changeLine({ scope: "shared", previous: "Old fact" })).toEqual({ label: "Forgot in MEMORY.md", entry: "Old fact" });
  });
});

describe("undoOf", () => {
  it("removes what was added", () => {
    expect(undoOf({ scope: "private", text: "Prefers tabs" })).toEqual({ op: "remove", scope: "private", text: "Prefers tabs" });
  });

  it("puts back what was replaced", () => {
    expect(undoOf({ scope: "shared", text: "New", previous: "Old" })).toEqual({
      op: "save",
      scope: "shared",
      text: "Old",
      replaces: "New",
    });
  });

  it("restores what was removed", () => {
    expect(undoOf({ scope: "private", previous: "Gone" })).toEqual({ op: "save", scope: "private", text: "Gone", replaces: null });
    expect(undoOf({ scope: "private" })).toBeNull();
  });
});

describe("commitDraft", () => {
  it("adds a new entry unless it's empty", () => {
    expect(commitDraft({ scope: "shared", original: null, text: "  Main is protected " })).toEqual({
      op: "save",
      scope: "shared",
      text: "Main is protected",
      replaces: null,
    });
    expect(commitDraft({ scope: "shared", original: null, text: "  " })).toBeNull();
  });

  it("replaces, removes or leaves an existing entry", () => {
    expect(commitDraft({ scope: "private", original: "A", text: "B" })).toEqual({ op: "save", scope: "private", text: "B", replaces: "A" });
    expect(commitDraft({ scope: "private", original: "A", text: "" })).toEqual({ op: "remove", scope: "private", text: "A" });
    expect(commitDraft({ scope: "private", original: "A", text: "A " })).toBeNull();
  });
});
