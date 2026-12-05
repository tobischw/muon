import { describe, expect, it } from "vitest";
import { parseSide, place } from "./placement";

const viewport = { width: 800, height: 600 };
const anchor = { top: 100, left: 100, width: 80, height: 30 };
const tip = { width: 60, height: 20 };

describe("place", () => {
  it("centers above the anchor", () => {
    expect(place(anchor, tip, viewport, "top", "center")).toEqual({ side: "top", top: 76, left: 110 });
  });

  it("aligns a menu below the anchor's start", () => {
    expect(place(anchor, { width: 160, height: 100 }, viewport, "bottom", "start")).toEqual({ side: "bottom", top: 134, left: 100 });
  });

  it("flips to the other side when the preferred one doesn't fit", () => {
    const nearTop = { ...anchor, top: 10 };
    expect(place(nearTop, tip, viewport, "top", "center").side).toBe("bottom");
    const nearBottom = { ...anchor, top: 560 };
    expect(place(nearBottom, { width: 160, height: 100 }, viewport, "bottom", "start").side).toBe("top");
  });

  it("keeps the preferred side when neither fits", () => {
    expect(place(anchor, { width: 60, height: 590 }, viewport, "bottom", "start").side).toBe("bottom");
  });

  it("stays inside the viewport horizontally", () => {
    const nearRight = { ...anchor, left: 780, width: 10 };
    expect(place(nearRight, tip, viewport, "top", "center").left).toBe(800 - 60 - 8);
    const nearLeft = { ...anchor, left: 0, width: 10 };
    expect(place(nearLeft, tip, viewport, "top", "center").left).toBe(8);
  });

  it("places beside the anchor", () => {
    expect(place(anchor, tip, viewport, "right", "center")).toEqual({ side: "right", left: 184, top: 105 });
  });
});

describe("parseSide", () => {
  it("accepts the four sides and falls back otherwise", () => {
    expect(parseSide("left", "top")).toBe("left");
    expect(parseSide(null, "top")).toBe("top");
    expect(parseSide("middle", "bottom")).toBe("bottom");
  });
});
