import { describe, expect, it } from "vitest";
import { dedent } from "./dedent";

describe("dedent", () => {
  it("removes shared indentation and surrounding blank lines", () => {
    expect(dedent("\n    # Title\n\n      - item\n    ")).toBe("# Title\n\n  - item");
  });

  it("leaves unindented text alone", () => {
    expect(dedent("a\n b")).toBe("a\n b");
  });

  it("handles empty text", () => {
    expect(dedent("  \n ")).toBe("");
  });
});
