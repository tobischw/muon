import { describe, expect, it } from "vitest";
import { formatRelative, formatTokens } from "./format";

describe("formatTokens", () => {
  it("keeps small counts exact", () => {
    expect(formatTokens(0)).toBe("0");
    expect(formatTokens(950)).toBe("950");
  });

  it("uses a lowercase k, with one decimal below 10k", () => {
    expect(formatTokens(4_321)).toBe("4.3k");
    expect(formatTokens(2_000)).toBe("2k");
    expect(formatTokens(9_999)).toBe("10k");
    expect(formatTokens(48_000)).toBe("48k");
    expect(formatTokens(200_000)).toBe("200k");
  });

  it("switches to M instead of showing 1000k", () => {
    expect(formatTokens(999_999)).toBe("1M");
    expect(formatTokens(1_048_576)).toBe("1M");
    expect(formatTokens(1_500_000)).toBe("1.5M");
  });
});

describe("formatRelative", () => {
  const now = 1_000_000_000;
  it("rounds to a coarse unit", () => {
    expect(formatRelative(now - 10_000, now)).toBe("just now");
    expect(formatRelative(now - 5 * 60_000, now)).toBe("5m ago");
    expect(formatRelative(now - 3 * 3_600_000, now)).toBe("3h ago");
    expect(formatRelative(now - 2 * 86_400_000, now)).toBe("2d ago");
  });

  it("never goes negative for clock skew", () => {
    expect(formatRelative(now + 5000, now)).toBe("just now");
  });
});
