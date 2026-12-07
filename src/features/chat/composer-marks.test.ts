import { describe, expect, it } from "vitest";
import { composerMarks, SKILL_MARK } from "./composer-marks";

const mika = { id: "muon-samples.mika/mika", name: "Mika", color: "#7c3aed" };

describe("composerMarks", () => {
  it("marks /skill tokens at line starts and @-mentions, and leaves the rest plain", () => {
    const runs = composerMarks("/review this\n@Mika thoughts? /tmp", [mika], new Set(["review"]));
    expect(runs.map((r) => r.text).join("")).toBe("/review this\n@Mika thoughts? /tmp");
    expect(runs[0]).toEqual({ text: "/review", className: SKILL_MARK });
    const mention = runs.find((r) => r.text === "@Mika");
    expect(mention?.style?.textDecorationColor).toBe("#7c3aed");
    expect(runs.filter((r) => r.className || r.style)).toHaveLength(2);
  });

  it("marks nothing for a skill it doesn't offer", () => {
    expect(composerMarks("/review now", [], new Set())).toEqual([{ text: "/review now" }]);
  });
});
