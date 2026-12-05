import { describe, expect, it } from "vitest";
import { agentColor, glyphTint, isRunning } from "./status";

describe("glyphTint", () => {
  it("gives neutral states the agent's color", () => {
    for (const status of ["idle", "done", "cancelled", "interrupted"] as const) {
      expect(glyphTint(status, 3)).toBe(agentColor(3));
    }
  });

  it("keeps the status color for states that need attention, or without an agent color", () => {
    for (const status of ["thinking", "working", "waiting", "failed"] as const) {
      expect(glyphTint(status, 3)).toBeNull();
    }
    expect(glyphTint("idle", undefined)).toBeNull();
  });
});

describe("isRunning", () => {
  it("returns true only while the agent is thinking or working", () => {
    expect(isRunning("thinking")).toBe(true);
    expect(isRunning("working")).toBe(true);
    for (const status of ["waiting", "idle", "done", "failed", "cancelled", "interrupted"] as const) {
      expect(isRunning(status)).toBe(false);
    }
  });
});
