import { describe, expect, it } from "vitest";
import type { ProjectContext } from "@/lib/protocol";
import { splitCode, updateReason } from "./context-byline";

const HOUR = 3_600_000;
const context = (reason: string | null): ProjectContext => ({ text: "# App", updatedAt: 0, agentId: "c1", baseSha: "abc", reason });

describe("updateReason", () => {
  it("says why and when an automatic update happened", () => {
    expect(updateReason(context("merging `muon/fix-tabs`"), 2 * HOUR)).toEqual([
      { text: "Updated after merging ", code: false },
      { text: "muon/fix-tabs", code: true },
      { text: ", 2h ago", code: false },
    ]);
  });

  it("has nothing to say for builds and edits", () => {
    expect(updateReason(context(null), HOUR)).toBeNull();
  });
});

describe("splitCode", () => {
  it("keeps unpaired backticks as text", () => {
    expect(splitCode("a `b")).toEqual([{ text: "a `b", code: false }]);
    expect(splitCode("`a` and `b`")).toEqual([
      { text: "a", code: true },
      { text: " and ", code: false },
      { text: "b", code: true },
    ]);
  });
});
