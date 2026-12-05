import { describe, expect, it } from "vitest";
import type { ProviderLimits, RateLimit } from "@/lib/protocol";
import { balanceText, hasLimits, hasPendingReset, rateLimitText, remainingNow, resetText } from "./limits";

const NOW = 1_000_000;

function limit(over: Partial<RateLimit> = {}): RateLimit {
  return { name: "Tokens", limit: 400_000, remaining: 380_000, resetsAt: NOW + 12_000, ...over };
}

function limits(over: Partial<ProviderLimits> = {}): ProviderLimits {
  return { providerId: "x", rateLimits: [], rateLimitsAt: null, balance: null, balanceAt: null, balanceError: null, ...over };
}

describe("balanceText", () => {
  it("prefers what is left, with the limit when known", () => {
    expect(balanceText({ remaining: 14.5, limit: 20, used: 5.5 })).toBe("$14.50 left of $20.00");
    expect(balanceText({ remaining: 14.5, limit: null, used: null })).toBe("$14.50 left");
  });

  it("falls back to what was used, then to nothing", () => {
    expect(balanceText({ remaining: null, limit: null, used: 5.5 })).toBe("$5.50 used");
    expect(balanceText({ remaining: null, limit: null, used: null })).toBeNull();
  });
});

describe("rate limits", () => {
  it("shows what is left until the reset, then the full limit", () => {
    expect(rateLimitText(limit(), NOW)).toBe("380K of 400K left");
    expect(resetText(limit(), NOW)).toBe("resets in 12s");
    expect(remainingNow(limit(), NOW + 12_000)).toBe(400_000);
    expect(resetText(limit(), NOW + 12_000)).toBeNull();
  });

  it("keeps small counts exact", () => {
    expect(rateLimitText(limit({ limit: 4000, remaining: 3998 }), NOW)).toBe("3,998 of 4,000 left");
  });

  it("copes with missing counts", () => {
    expect(rateLimitText(limit({ limit: null, resetsAt: null, remaining: 49 }), NOW)).toBe("49 left");
    expect(rateLimitText(limit({ remaining: null, resetsAt: null }), NOW)).toBe("400K");
    expect(rateLimitText(limit({ limit: null, remaining: null }), NOW)).toBeNull();
  });

  it("ticks only while a reset is ahead", () => {
    expect(hasPendingReset(limits({ rateLimits: [limit()] }), NOW)).toBe(true);
    expect(hasPendingReset(limits({ rateLimits: [limit()] }), NOW + 12_000)).toBe(false);
    expect(hasPendingReset(undefined, NOW)).toBe(false);
  });
});

describe("hasLimits", () => {
  it("needs credit, a credit error or a rate limit", () => {
    expect(hasLimits(undefined)).toBe(false);
    expect(hasLimits(limits())).toBe(false);
    expect(hasLimits(limits({ balance: { remaining: null, limit: null, used: null } }))).toBe(false);
    expect(hasLimits(limits({ balance: { remaining: 1, limit: null, used: null } }))).toBe(true);
    expect(hasLimits(limits({ balanceError: "401" }))).toBe(true);
    expect(hasLimits(limits({ rateLimits: [limit()] }))).toBe(true);
  });
});
