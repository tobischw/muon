import { describe, expect, it } from "vitest";
import { MAX_PICTURE_FILE, pictureFile, pictureFileProblem } from "./profile";

describe("pictureFileProblem", () => {
  it("takes the image types the engine reads, up to 20 MB", () => {
    for (const type of ["image/png", "image/jpeg", "image/gif", "image/webp"]) {
      expect(pictureFileProblem({ type, size: 1000 })).toBeNull();
    }
    expect(pictureFileProblem({ type: "image/png", size: MAX_PICTURE_FILE + 1 })).toMatch(/20 MB/);
  });

  it("refuses what isn't one", () => {
    for (const type of ["image/svg+xml", "image/heic", "application/pdf", ""]) {
      expect(pictureFileProblem({ type, size: 10 })).toMatch(/PNG, JPEG, GIF or WebP/);
    }
  });
});

describe("pictureFile", () => {
  it("takes the first image among several files", () => {
    const notes = { type: "text/plain", name: "notes.txt" };
    const photo = { type: "image/jpeg", name: "me.jpg" };
    expect(pictureFile([notes, photo])).toBe(photo);
    expect(pictureFile([notes])).toBe(notes);
    expect(pictureFile([])).toBeNull();
  });
});
