import { describe, expect, it } from "vitest";
import { isRunning } from "./status";

describe("isRunning", () => {
  it("returns true only while the agent is thinking or working", () => {
    expect(isRunning("thinking")).toBe(true);
    expect(isRunning("working")).toBe(true);
    for (const status of ["waiting", "idle", "done", "failed", "cancelled", "interrupted"] as const) {
      expect(isRunning(status)).toBe(false);
    }
  });
});
