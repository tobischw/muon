import { describe, expect, it } from "vitest";
import type { ExtensionSource } from "@/lib/protocol";
import { canRate, filledStars, ratingDescription, ratingLabel, ratingPrivacyNote, starLabel, starsForKey } from "./rating";

const marketplace = (sourceId: string): { source: ExtensionSource } => ({ source: { kind: "marketplace", sourceId, url: "https://x.dev", sha256: "" } });

describe("rating labels", () => {
  it("shows one muted star, the average to one decimal and the count", () => {
    expect(ratingLabel({ average: 4.6, count: 128 })).toBe("★ 4.6 (128)");
    expect(ratingLabel({ average: 5, count: 1 })).toBe("★ 5.0 (1)");
    expect(ratingLabel({ average: 4.25, count: 12_400 })).toBe("★ 4.3 (12k)");
  });

  it("shows nothing for a source without ratings", () => {
    expect(ratingLabel(null)).toBeNull();
    expect(ratingLabel({ average: 4, count: 0 })).toBeNull();
  });

  it("says where a rating comes from and where yours goes", () => {
    expect(ratingDescription({ average: 4.6, count: 128 }, "Local")).toBe("Rated 4.6 out of 5 by 128 people in Local");
    expect(ratingDescription({ average: 5, count: 1 }, "Local")).toBe("Rated 5.0 out of 5 by 1 person in Local");
    expect(ratingPrivacyNote("Muon Marketplace (local)")).toBe("Your rating is sent to Muon Marketplace (local) with a random id used only there");
  });
});

describe("the rating control", () => {
  const detail = { source: "local", acceptsRatings: true };

  it("is offered for extensions installed from a source that takes ratings", () => {
    expect(canRate(detail, marketplace("local"), null)).toBe(true);
    expect(canRate({ ...detail, acceptsRatings: false }, marketplace("local"), null)).toBe(false);
    expect(canRate(null, marketplace("local"), null)).toBe(false);
  });

  it("isn't offered before installing, or for a copy from another source, unless rated before", () => {
    expect(canRate(detail, null, null)).toBe(false);
    expect(canRate(detail, marketplace("other"), null)).toBe(false);
    expect(canRate(detail, { source: { kind: "folder", path: "/x" } }, null)).toBe(false);
    expect(canRate(detail, null, 4)).toBe(true);
  });

  it("previews the hovered star, else shows the saved rating", () => {
    expect(filledStars(null, null)).toBe(0);
    expect(filledStars(null, 4)).toBe(4);
    expect(filledStars(2, 4)).toBe(2);
    expect(filledStars(5, null)).toBe(5);
  });

  it("labels each star and moves with the keyboard within 1 to 5", () => {
    expect(starLabel(1)).toBe("Rate 1 star");
    expect(starLabel(3)).toBe("Rate 3 stars");
    expect(starsForKey("ArrowRight", null)).toBe(1);
    expect(starsForKey("ArrowRight", 5)).toBe(5);
    expect(starsForKey("ArrowLeft", 1)).toBe(1);
    expect(starsForKey("ArrowDown", 3)).toBe(2);
    expect(starsForKey("Home", 4)).toBe(1);
    expect(starsForKey("End", null)).toBe(5);
    expect(starsForKey("a", 3)).toBeNull();
  });
});
