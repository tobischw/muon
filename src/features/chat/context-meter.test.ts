import { describe, expect, it } from "vitest";
import type { ContextUsage, RateLimit } from "@/lib/protocol";
import { contextLines, contextWarning, percentLabel, providerOf, rateLimitLine, readContext } from "./context-meter";

function usage(over: Partial<ContextUsage> = {}): ContextUsage {
  return {
    model: "anthropic:claude-opus-5-5",
    promptTokens: 84_000,
    cachedTokens: 0,
    turnOutputTokens: 0,
    contextWindow: 200_000,
    maxOutputTokens: 32_000,
    compactAt: 150_000,
    ...over,
  };
}

function limit(over: Partial<RateLimit> = {}): RateLimit {
  return { name: "Requests", limit: 4_000, remaining: 3_940, resetsAt: null, ...over };
}

describe("readContext", () => {
  it("measures against the window and the compaction point", () => {
    expect(readContext(usage())).toEqual({ used: 84_000, fraction: 0.42, untilCompaction: 66_000, untilFull: 116_000, level: "normal" });
  });

  it("leaves window numbers null when the window is unknown", () => {
    const reading = readContext(usage({ contextWindow: null }));
    expect(reading.fraction).toBeNull();
    expect(reading.untilFull).toBeNull();
    expect(reading.untilCompaction).toBe(66_000);
  });

  it("treats a zero window as unknown", () => {
    expect(readContext(usage({ contextWindow: 0 })).fraction).toBeNull();
  });

  it("never goes below zero or past full", () => {
    const reading = readContext(usage({ promptTokens: 230_000 }));
    expect(reading.fraction).toBe(1);
    expect(reading.untilFull).toBe(0);
    expect(reading.untilCompaction).toBe(0);
  });

  it("is near within 10% of the compaction point or past it", () => {
    expect(readContext(usage({ promptTokens: 134_000 })).level).toBe("normal");
    expect(readContext(usage({ promptTokens: 135_000 })).level).toBe("near");
    expect(readContext(usage({ promptTokens: 160_000 })).level).toBe("near");
  });

  it("is full within 10% of the window", () => {
    expect(readContext(usage({ promptTokens: 179_000 })).level).toBe("near");
    expect(readContext(usage({ promptTokens: 180_000 })).level).toBe("full");
  });

  it("can be near but never full without a window", () => {
    expect(readContext(usage({ contextWindow: null, promptTokens: 140_000 })).level).toBe("near");
    expect(readContext(usage({ contextWindow: null, promptTokens: 900_000 })).level).toBe("near");
    expect(readContext(usage({ contextWindow: null, promptTokens: 1_000 })).level).toBe("normal");
  });
});

describe("percentLabel", () => {
  it("rounds to whole percents within 0 to 100", () => {
    expect(percentLabel(0.623)).toBe("62%");
    expect(percentLabel(0)).toBe("0%");
    expect(percentLabel(1.4)).toBe("100%");
  });
});

describe("contextLines", () => {
  it("shows size, room left and the compaction point", () => {
    expect(contextLines(usage())).toEqual(["84k of 200k tokens · 116k left", "Compacts at 150k (66k away)"]);
  });

  it("says when the compaction point is reached", () => {
    expect(contextLines(usage({ promptTokens: 152_000 }))[1]).toBe("Compacts at 150k (reached)");
  });

  it("shows only what's known when the window is unknown", () => {
    expect(contextLines(usage({ contextWindow: null }))).toEqual(["84k tokens · compacts at 150k"]);
  });

  it("adds cache and this turn's output when there are any", () => {
    const lines = contextLines(usage({ promptTokens: 100_000, cachedTokens: 71_000, turnOutputTokens: 3_200 }));
    expect(lines.slice(2)).toEqual(["Cached: 71% of the last request", "Output this turn: 3.2k"]);
  });

  it("adds the rate limits the provider reported", () => {
    const lines = contextLines(
      usage(),
      [limit(), limit({ name: "Tokens", limit: 2_000_000, remaining: 1_900_000 }), limit({ name: "Unknown", remaining: null })],
      0,
    );
    expect(lines.slice(2)).toEqual(["Requests: 3,940 left", "Tokens: 1.9M left"]);
  });

  it("formats small and large counts compactly", () => {
    expect(contextLines(usage({ promptTokens: 950, contextWindow: 1_048_576, compactAt: 838_861 }))).toEqual([
      "950 of 1M tokens · 1M left",
      "Compacts at 839k (838k away)",
    ]);
  });
});

describe("rateLimitLine", () => {
  it("is exact below 10,000 and compact above", () => {
    expect(rateLimitLine(limit({ remaining: 49 }), 0)).toBe("Requests: 49 left");
    expect(rateLimitLine(limit({ name: "Tokens", remaining: 380_000 }), 0)).toBe("Tokens: 380k left");
  });

  it("counts a limit as full again once its reset has passed", () => {
    expect(rateLimitLine(limit({ remaining: 0, resetsAt: 1_000 }), 2_000)).toBe("Requests: 4,000 left");
    expect(rateLimitLine(limit({ remaining: 0, resetsAt: 3_000 }), 2_000)).toBe("Requests: 0 left");
  });

  it("is null when the provider didn't say what's left", () => {
    expect(rateLimitLine(limit({ remaining: null }), 0)).toBeNull();
  });
});

describe("contextWarning", () => {
  it("is null while there's room", () => {
    expect(contextWarning(usage())).toBeNull();
  });

  it("says how full it is near compaction or the window", () => {
    expect(contextWarning(usage({ promptTokens: 140_000 }))).toBe("Context 70% full · compacts soon");
    expect(contextWarning(usage({ promptTokens: 182_000 }))).toBe("Context 91% full · compacts soon");
  });

  it("gives the size instead of a percent when the window is unknown", () => {
    expect(contextWarning(usage({ contextWindow: null, promptTokens: 140_000 }))).toBe("Context at 140k tokens · compacts soon");
  });
});

describe("providerOf", () => {
  it("takes the provider from a qualified id, and Anthropic for bare ones", () => {
    expect(providerOf("openai:gpt-5")).toBe("openai");
    expect(providerOf("claude-opus-5-5")).toBe("anthropic");
  });
});
