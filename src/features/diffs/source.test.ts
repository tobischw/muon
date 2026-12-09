import { describe, expect, it } from "vitest";
import { panelKey, panelTitle } from "@/features/workspace/panels";
import { diffSourceKey, diffSourceLabel } from "./source";

describe("diff sources", () => {
  it("give one key per file and step", () => {
    expect(diffSourceKey(undefined)).toBe("");
    expect(diffSourceKey({ turn: 3 })).toBe("@turn3");
    expect(diffSourceKey({ callId: "c1" })).toBe("@call:c1");
    expect(diffSourceKey({ itemKey: "42", block: 1 })).toBe("@item:42#1");
  });

  it("make diff tabs of different steps distinct, and the same step the same tab", () => {
    const base = { kind: "diff", agentId: "t1", path: "src/a.ts" } as const;
    const keys = [
      panelKey(base),
      panelKey({ ...base, source: { turn: 1 } }),
      panelKey({ ...base, source: { turn: 2 } }),
      panelKey({ ...base, source: { callId: "c1" } }),
      panelKey({ ...base, source: { itemKey: "9", block: 0 } }),
    ];
    expect(new Set(keys).size).toBe(keys.length);
    expect(panelKey({ ...base, source: { callId: "c1" } })).toBe(keys[3]);
  });

  it("keep a turn's changes apart from the thread's", () => {
    expect(panelKey({ kind: "sourceControl", rootId: "t1" })).not.toBe(panelKey({ kind: "sourceControl", rootId: "t1", turn: 2 }));
    expect(panelTitle({ kind: "sourceControl", rootId: "t1", turn: 2 })).toBe("Turn 2 changes");
  });

  it("label the step in the title", () => {
    expect(diffSourceLabel(undefined)).toBe("changes");
    expect(panelTitle({ kind: "diff", agentId: "t1", path: "src/a.ts", source: { turn: 4 } })).toBe("a.ts (turn 4)");
    expect(panelTitle({ kind: "diff", agentId: "t1", path: "src/a.ts", source: { callId: "c" } })).toBe("a.ts (edit)");
  });
});
