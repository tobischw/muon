import { describe, expect, it } from "vitest";
import type { ToolResult } from "@/lib/protocol";
import { summaryShows } from "./tool-summary";

const result = (over: Partial<ToolResult>): ToolResult => ({ callId: "c", ok: true, summary: "exit 0", output: "", patch: null, images: [], ...over });

describe("summaryShows", () => {
  it("hides a routine summary until hover", () => {
    expect(summaryShows(result({}))).toBe("hover");
  });

  it("always shows what a read cost", () => {
    expect(summaryShows(result({ summary: "lines 120–180" }), "read_file")).toBe("always");
    expect(summaryShows(result({ summary: "unchanged" }), "read_file")).toBe("always");
    expect(summaryShows(result({ summary: "5 results" }), "web_search")).toBe("always");
    expect(summaryShows(result({ summary: "3 matches" }), "grep")).toBe("hover");
  });

  it("always shows failures and diff counts", () => {
    expect(summaryShows(result({ ok: false, summary: "exit 1" }))).toBe("always");
    expect(summaryShows(result({ summary: "+5", patch: { path: "a.ts", before: "", after: "x" } }))).toBe("always");
  });
});
