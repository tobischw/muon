import { describe, expect, it } from "vitest";
import { NOT_LOADED, avatarFace, pictureLoaded, pictureUrl } from "./avatar";

const HASH = "9f2c4e1a7b3d5f60c8e2a4b6d8f0e1c3a5b7d9f1e3c5a7b9d1f3e5c7a9b1d3f5";

describe("pictureUrl", () => {
  it("names a picture by its host and hash, so the same picture is one cache entry", () => {
    expect(pictureUrl("r_7q2mx4", HASH, false)).toBe(`muon-avatar://localhost/r_7q2mx4/${HASH}`);
    expect(pictureUrl("local", HASH, true)).toBe(`http://muon-avatar.localhost/local/${HASH}`);
    expect(pictureUrl("r_7q2mx4", HASH, false)).toBe(pictureUrl("r_7q2mx4", HASH, false));
    expect(pictureUrl("local", HASH, false)).not.toBe(pictureUrl("r_7q2mx4", HASH, false));
  });

  it("is null without a picture, a runner, or for anything that isn't a hash", () => {
    expect(pictureUrl("local", undefined, false)).toBeNull();
    expect(pictureUrl(null, HASH, false)).toBeNull();
    for (const bad of ["../config.json", HASH.toUpperCase(), `${HASH}/x`, "abc"]) {
      expect(pictureUrl("local", bad, false)).toBeNull();
    }
    expect(pictureUrl("../local", HASH, false)).toBeNull();
  });
});

describe("avatarFace", () => {
  const url = pictureUrl("local", HASH, false);

  it("shows initials without a picture and while it loads", () => {
    expect(avatarFace(null, NOT_LOADED)).toBe("initials");
    expect(avatarFace(url, NOT_LOADED)).toBe("initials");
  });

  it("shows the picture once it loaded, and initials again for a new one until that loads", () => {
    expect(avatarFace(url, pictureLoaded(url!))).toBe("picture");
    const next = pictureUrl("local", "0".repeat(64), false);
    expect(avatarFace(next, pictureLoaded(url!))).toBe("initials");
  });

  it("keeps initials when the picture is removed or fails", () => {
    expect(avatarFace(null, pictureLoaded(url!))).toBe("initials");
    // A failed load never marks it loaded.
    expect(avatarFace(url, { src: url, loaded: false })).toBe("initials");
  });
});
