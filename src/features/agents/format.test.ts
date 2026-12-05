import { describe, expect, it } from "vitest";
import { formatDuration, formatTokens } from "./format";

describe("format", () => {
  it("formats durations compactly", () => {
    expect(formatDuration(4_200)).toBe("4s");
    expect(formatDuration(134_000)).toBe("2m 14s");
    expect(formatDuration(3_720_000)).toBe("1h 02m");
  });

  it("formats token counts", () => {
    expect(formatTokens(950)).toBe("950");
    expect(formatTokens(4_321)).toBe("4.3k");
    expect(formatTokens(48_000)).toBe("48k");
  });
});
