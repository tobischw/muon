import { describe, expect, it } from "vitest";
import { MAX_FILES, MAX_TOTAL_BYTES, classifyFile, fitImage, fitWithinLimits, formatBytes, insertReference } from "./rules";

describe("classifyFile", () => {
  it("knows images by type or extension", () => {
    expect(classifyFile("shot.png", "image/png")).toBe("image");
    expect(classifyFile("IMG_0001.HEIC", "")).toBe("image");
    expect(classifyFile("photo", "image/jpeg")).toBe("image");
  });

  it("reads SVG as text, since it's markup", () => {
    expect(classifyFile("logo.svg", "image/svg+xml")).toBe("text");
  });

  it("knows PDFs, text and code", () => {
    expect(classifyFile("spec.pdf", "")).toBe("pdf");
    expect(classifyFile("server.log", "")).toBe("text");
    expect(classifyFile("main.rs", "")).toBe("text");
    expect(classifyFile("data", "application/json")).toBe("text");
    expect(classifyFile("Dockerfile", "")).toBe("text");
  });

  it("treats anything else as a plain file", () => {
    expect(classifyFile("archive.zip", "application/zip")).toBe("file");
    expect(classifyFile("design.fig", "")).toBe("file");
  });
});

describe("fitWithinLimits", () => {
  const files = (n: number, size = 1) => Array.from({ length: n }, () => ({ size }));

  it("accepts everything within the limits", () => {
    expect(fitWithinLimits(files(2), files(3))).toEqual({ accepted: files(3), problem: null });
  });

  it("stops at the file count", () => {
    const { accepted, problem } = fitWithinLimits(files(MAX_FILES - 1), files(3));
    expect(accepted).toHaveLength(1);
    expect(problem).toBe("count");
  });

  it("skips files over the total size but keeps smaller ones after them", () => {
    const big = { size: MAX_TOTAL_BYTES };
    const small = { size: 10 };
    const { accepted, problem } = fitWithinLimits([{ size: 100 }], [big, small]);
    expect(accepted).toEqual([small]);
    expect(problem).toBe("size");
  });
});

describe("fitImage", () => {
  it("leaves small images alone", () => {
    expect(fitImage(800, 600)).toEqual({ width: 800, height: 600 });
  });

  it("scales the long edge down to the limit", () => {
    expect(fitImage(4000, 3000)).toEqual({ width: 2000, height: 1500 });
    expect(fitImage(1000, 9000)).toEqual({ width: 222, height: 2000 });
  });
});

describe("insertReference", () => {
  it("spaces the path from the words around it", () => {
    expect(insertReference("look at", 7, "src/a.ts")).toEqual({ text: "look at src/a.ts ", cursor: 17 });
    expect(insertReference("fix  please", 4, "b.rs")).toEqual({ text: "fix b.rs please", cursor: 8 });
    expect(insertReference("", 0, "c.md")).toEqual({ text: "c.md ", cursor: 5 });
  });
});

describe("formatBytes", () => {
  it("picks a readable unit", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(2048)).toBe("2 KB");
    expect(formatBytes(3.5 * 1024 * 1024)).toBe("3.5 MB");
  });
});
