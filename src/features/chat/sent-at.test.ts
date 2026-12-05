import { describe, expect, it } from "vitest";
import { timeLabel } from "./sent-at";

const at = (y: number, m: number, d: number, h: number, min: number) => new Date(y, m - 1, d, h, min).getTime();

describe("timeLabel", () => {
  const now = at(2026, 12, 5, 15, 0);

  it("says today and yesterday", () => {
    expect(timeLabel("Sent", at(2026, 12, 5, 10, 42), now, "en-US")).toBe("Sent today at 10:42 AM");
    expect(timeLabel("Sent", at(2026, 12, 4, 18, 5), now, "en-US")).toBe("Sent yesterday at 6:05 PM");
  });

  it("names the day further back, and the year once it differs", () => {
    expect(timeLabel("Thought", at(2026, 12, 1, 9, 12), now, "en-US")).toBe("Thought Tue, Dec 1 at 9:12 AM");
    expect(timeLabel("Sent", at(2025, 11, 30, 9, 12), now, "en-US")).toBe("Sent Sun, Nov 30, 2025 at 9:12 AM");
  });
});
