import { describe, expect, it } from "vitest";
import type { ArtifactFile } from "@/lib/protocol";
import { dayLabel, gallerySections } from "./gallery";

const now = new Date(2026, 11, 4, 15, 0).getTime();
const at = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime();
const file = (path: string, modifiedAt: number): ArtifactFile => ({ path: `artifact:${path}`, bytes: 1, modifiedAt });

describe("dayLabel", () => {
  it("names today and yesterday by calendar day", () => {
    expect(dayLabel(at(4, 0), now)).toBe("Today");
    expect(dayLabel(at(3, 23), now)).toBe("Yesterday");
    expect(dayLabel(at(1, 12), now)).not.toMatch(/Today|Yesterday/);
  });
});

describe("gallerySections", () => {
  it("puts screenshots first, newest first by day, then other images", () => {
    const sections = gallerySections(
      [
        file("plan.md", at(4, 14)),
        file("screenshots/a.png", at(3, 9)),
        file("logo.svg", at(4, 10)),
        file("screenshots/c.png", at(4, 12)),
        file("screenshots/b.png", at(4, 8)),
      ],
      now,
    );
    expect(sections.map((s) => [s.label, s.files.map((f) => f.path)])).toEqual([
      ["Today", ["artifact:screenshots/c.png", "artifact:screenshots/b.png"]],
      ["Yesterday", ["artifact:screenshots/a.png"]],
      ["Other images", ["artifact:logo.svg"]],
    ]);
  });

  it("calls other images just images when there are no screenshots", () => {
    expect(gallerySections([file("shots/x.png", at(4, 1))], now).map((s) => s.label)).toEqual(["Images"]);
    expect(gallerySections([file("plan.md", at(4, 1))], now)).toEqual([]);
  });
});
