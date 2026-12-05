import { describe, expect, it } from "vitest";
import { compactionLabel } from "./compaction";

describe("compactionLabel", () => {
  it("says why it compacted", () => {
    expect(compactionLabel({ summary: "s", reason: "threshold" })).toBe("Compacted at the limit");
    expect(compactionLabel({ summary: "s", reason: "turnStart" })).toBe("Compacted before this turn");
    expect(compactionLabel({ summary: "s", reason: "idle" })).toBe("Compacted while idle");
    expect(compactionLabel({ summary: "s", reason: "phaseDone" })).toBe("Compacted after finishing tasks");
  });

  it("counts cleared tool outputs when nothing was summarized", () => {
    expect(compactionLabel({ summary: null, reason: "idle", clearedOutputs: 14 })).toBe("Cleared 14 old tool outputs");
    expect(compactionLabel({ summary: null, reason: "idle", clearedOutputs: 1 })).toBe("Cleared 1 old tool output");
  });

  it("names the reason when it also summarized", () => {
    expect(compactionLabel({ summary: "s", reason: "threshold", clearedOutputs: 14 })).toBe("Compacted at the limit");
  });

  it("adds what it saved, when known", () => {
    expect(compactionLabel({ summary: null, reason: "idle", clearedOutputs: 14, savedTokens: 38_000 })).toBe(
      "Cleared 14 old tool outputs · saved ~38k tokens",
    );
    expect(compactionLabel({ summary: "s", reason: "threshold", savedTokens: 0 })).toBe("Compacted at the limit");
  });

  it("keeps the old label for events from before reasons", () => {
    expect(compactionLabel({ summary: "s" })).toBe("Context compacted");
    expect(compactionLabel({ summary: null })).toBe("Context compacted");
  });
});
