import { describe, expect, it } from "vitest";
import type { LayoutSpec } from "@/lib/protocol";
import { describeSpec, glyphBoxes } from "./describe";

const website: LayoutSpec = {
  sidebar: ["fileTree"],
  main: { split: "row", children: [{ panels: ["thread"], size: 0.5 }, { panels: [{ browser: "http://localhost:5173" }, "changes"] }] },
};

describe("describeSpec", () => {
  it("says where things go from the thread", () => {
    expect(describeSpec(website)).toBe("Browser beside the thread");
    const game: LayoutSpec = {
      sidebar: [],
      main: { split: "row", children: [{ split: "column", children: [{ panels: ["thread", "changes", "search"] }, { panels: ["terminal"] }] }, { panels: ["artifacts"] }] },
    };
    expect(describeSpec(game)).toBe("Terminal under the thread, Artifacts beside the thread, Changes and Search behind it");
    const agents: LayoutSpec = { sidebar: [], main: { split: "column", children: [{ panels: ["processes"] }, { split: "row", children: [{ panels: ["thread"] }, { panels: ["thread"] }] }] } };
    expect(describeSpec(agents)).toBe("Processes above the thread, another thread beside the thread");
    expect(describeSpec({ sidebar: [], main: { panels: ["thread"] } })).toBe("Just the thread");
  });
});

describe("glyphBoxes", () => {
  it("draws the sidebar, then the groups by their sizes, with the thread's filled", () => {
    const boxes = glyphBoxes(website);
    expect(boxes).toHaveLength(3);
    expect(boxes[0]).toMatchObject({ x: 0, w: 0.24, thread: false });
    expect(boxes[1].thread).toBe(true);
    expect(boxes[2].thread).toBe(false);
    // Equal halves of what's right of the sidebar, less the gap between them.
    expect(boxes[1].w).toBeCloseTo(boxes[2].w);
    expect(boxes[2].x + boxes[2].w).toBeCloseTo(1);
  });
});
