import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { clockNow, runningClocks, subscribeClock } from "./clock";

describe("clock", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(1_000_000);
  });
  afterEach(() => vi.useRealTimers());

  it("shares one timer between subscribers of the same interval", () => {
    const a = vi.fn();
    const b = vi.fn();
    const offA = subscribeClock(1000, a);
    const offB = subscribeClock(1000, b);
    expect(runningClocks()).toBe(1);
    expect(vi.getTimerCount()).toBe(1);

    vi.advanceTimersByTime(3000);
    expect(a).toHaveBeenCalledTimes(3);
    expect(b).toHaveBeenCalledTimes(3);
    expect(clockNow(1000)).toBe(1_003_000);

    offA();
    expect(runningClocks()).toBe(1);
    offB();
    expect(runningClocks()).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("runs a coarser clock on its own interval", () => {
    const fine = vi.fn();
    const coarse = vi.fn();
    const offFine = subscribeClock(1000, fine);
    const offCoarse = subscribeClock(60_000, coarse);
    expect(runningClocks()).toBe(2);

    vi.advanceTimersByTime(60_000);
    expect(fine).toHaveBeenCalledTimes(60);
    expect(coarse).toHaveBeenCalledTimes(1);
    offFine();
    offCoarse();
    expect(runningClocks()).toBe(0);
  });

  it("is stable between ticks and catches up when read while stopped", () => {
    const off = subscribeClock(5000, () => {});
    const first = clockNow(5000);
    vi.advanceTimersByTime(4000);
    expect(clockNow(5000)).toBe(first);
    off();

    vi.advanceTimersByTime(60_000);
    expect(clockNow(5000)).toBe(Date.now());
  });
});
