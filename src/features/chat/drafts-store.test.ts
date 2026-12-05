import { describe, expect, it } from "vitest";
import { useDrafts, withRestored } from "./drafts-store";

describe("withRestored", () => {
  it("replaces an empty draft", () => {
    expect(withRestored("", "fix the test")).toBe("fix the test");
    expect(withRestored("  \n", "fix the test")).toBe("fix the test");
  });

  it("goes ahead of text typed since", () => {
    expect(withRestored("also lint", "fix the test")).toBe("fix the test\n\nalso lint");
  });
});

describe("useDrafts.restore", () => {
  it("fills the agent's draft and bumps its focus counter", () => {
    const { setDraft, restore } = useDrafts.getState();
    setDraft("a", "typed");
    restore("a", "queued");
    restore("b", "other");
    const { drafts, restored } = useDrafts.getState();
    expect(drafts).toEqual({ a: "queued\n\ntyped", b: "other" });
    expect(restored).toEqual({ a: 1, b: 1 });
  });
});
