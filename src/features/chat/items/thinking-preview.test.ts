import { describe, expect, it } from "vitest";
import { thinkingPreview } from "./thinking-preview";

describe("thinkingPreview", () => {
  it("falls back to Thinking when the text is blank", () => {
    expect(thinkingPreview("", false)).toBe("Thinking");
    expect(thinkingPreview("   \n\n  ", true)).toBe("Thinking");
  });

  it("shows the first non-empty line once settled", () => {
    expect(thinkingPreview("\n  First thought\nSecond thought\n", false)).toBe("First thought");
  });

  it("shows the latest non-empty line while streaming", () => {
    expect(thinkingPreview("First thought\nSecond thought\n\n  Latest line  \n", true)).toBe("Latest line");
  });

  it("strips markdown markers from settled and live previews", () => {
    expect(thinkingPreview("**Analyzing the request**\n\nLet us read the file.", false)).toBe("Analyzing the request");
    expect(thinkingPreview("### Planning the fix ###\nDetails", false)).toBe("Planning the fix");
    expect(thinkingPreview("**Plan**: check `ThinkingRow.tsx`", false)).toBe("Plan: check ThinkingRow.tsx");
    expect(thinkingPreview("- [x] Inspect [ThinkingRow](https://example.com)", false)).toBe("Inspect ThinkingRow");
    expect(thinkingPreview("1. Review *italic* and ~~old~~ notes", false)).toBe("Review italic and old notes");
    expect(thinkingPreview("> > **Bold with *italic* inside**", false)).toBe("Bold with italic inside");
    expect(thinkingPreview("![diagram](chart.png) overview", false)).toBe("diagram overview");
    expect(thinkingPreview("First line\n**Checking the build", true)).toBe("Checking the build");
  });

  it("keeps math asterisks and underscores inside identifiers", () => {
    expect(thinkingPreview("Compute 2 * 3 * 4 for foo_bar_baz", false)).toBe("Compute 2 * 3 * 4 for foo_bar_baz");
  });

  it("skips fences and thematic breaks", () => {
    expect(thinkingPreview("\n\n---\n```ts\nconst x = 1;", false)).toBe("const x = 1;");
    expect(thinkingPreview("const x = 1;\n```\n---", true)).toBe("const x = 1;");
    expect(thinkingPreview("   \n---\n  ", false)).toBe("Thinking");
  });
});
