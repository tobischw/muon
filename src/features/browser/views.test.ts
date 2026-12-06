import { describe, expect, it } from "vitest";
import { browserIdOf, placementFor, placementKey } from "./views";
import { NO_OCCLUSION } from "./overlays";

const BOX = { x: 10, y: 20, width: 300, height: 200 };

describe("placementFor", () => {
  it("places a shown page over its viewport", () => {
    expect(placementFor({ shown: true, hasPage: true }, BOX, NO_OCCLUSION)).toEqual(BOX);
  });

  it("hides a page that is hidden, empty, collapsed or covered", () => {
    expect(placementFor({ shown: false, hasPage: true }, BOX, NO_OCCLUSION)).toBeNull();
    expect(placementFor({ shown: true, hasPage: false }, BOX, NO_OCCLUSION)).toBeNull();
    expect(placementFor({ shown: true, hasPage: true }, null, NO_OCCLUSION)).toBeNull();
    expect(placementFor({ shown: true, hasPage: true }, { ...BOX, width: 0 }, NO_OCCLUSION)).toBeNull();
    expect(placementFor({ shown: true, hasPage: true }, BOX, { boxes: [{ x: 0, y: 0, width: 50, height: 50 }], dragging: false })).toBeNull();
    expect(placementFor({ shown: true, hasPage: true }, BOX, { boxes: [], dragging: true })).toBeNull();
  });
});

describe("placementKey", () => {
  it("ignores sub-pixel jitter and tells hidden apart", () => {
    expect(placementKey(BOX)).toBe(placementKey({ ...BOX, x: 10.1 }));
    expect(placementKey(BOX)).not.toBe(placementKey({ ...BOX, width: 301 }));
    expect(placementKey(null)).toBe("");
  });
});

describe("browserIdOf", () => {
  it("makes a plain id from a dock panel id", () => {
    expect(browserIdOf("browser:3f2a-11")).toBe("3f2a-11");
    expect(browserIdOf("a/b c")).toBe("a-b-c");
  });
});
