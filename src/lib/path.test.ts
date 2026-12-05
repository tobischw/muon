import { describe, expect, it } from "vitest";
import { fileName } from "./path";

describe("fileName", () => {
  it("takes the last segment for either separator", () => {
    expect(fileName("src/a/b.ts")).toBe("b.ts");
    expect(fileName("C:\\work\\notes.md")).toBe("notes.md");
    expect(fileName("README.md")).toBe("README.md");
  });

  it("falls back to the path when the last segment is empty", () => {
    expect(fileName("src/")).toBe("src/");
  });
});
