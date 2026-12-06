import { describe, expect, it } from "vitest";
import type { LayoutSpec } from "@/lib/protocol";
import { describeSpec, glyphBoxes, wireframeRects } from "./describe";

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

describe("wireframeRects", () => {
  const review: LayoutSpec = {
    sidebar: [],
    main: { split: "row", children: [{ split: "column", size: 0.4, children: [{ panels: ["thread"] }, { panels: ["terminal"] }] }, { panels: ["changes"] }] },
  };

  it("draws every group inside the picture, half a pixel in", () => {
    const rects = wireframeRects(review, 56, 40);
    expect(rects).toHaveLength(4);
    for (const rect of rects) {
      expect(rect.x).toBeGreaterThanOrEqual(0.5);
      expect(rect.y).toBeGreaterThanOrEqual(0.5);
      expect(rect.x + rect.width).toBeLessThanOrEqual(56);
      expect(rect.y + rect.height).toBeLessThanOrEqual(40);
    }
  });

  it("stacks a column and sizes a row by its fractions", () => {
    const [sidebar, thread, terminal, changes] = wireframeRects(review, 56, 40);
    expect(sidebar).toMatchObject({ x: 0.5, y: 0.5, thread: false });
    expect(sidebar.height).toBeCloseTo(39);
    // The thread over the terminal, in the same column.
    expect(thread.thread).toBe(true);
    expect(terminal.x).toBeCloseTo(thread.x);
    expect(terminal.y).toBeGreaterThan(thread.y + thread.height);
    // Changes takes the larger share of the row.
    expect(changes.x).toBeGreaterThan(thread.x + thread.width);
    expect(changes.width).toBeGreaterThan(thread.width);
  });

  it("keeps a box too thin to draw visible", () => {
    const crowded: LayoutSpec = { sidebar: [], main: { split: "row", children: [{ panels: ["thread"], size: 0.98 }, { panels: ["changes"] }] } };
    expect(wireframeRects(crowded, 20, 14).every((rect) => rect.width >= 0.5)).toBe(true);
  });
});
