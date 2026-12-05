import { describe, expect, it } from "vitest";
import { fitChunk, logText } from "./chunks";

describe("fitChunk", () => {
  const chunk = (offset: number, end: number) => ({ offset, end, text: "x" });

  it("skips what the view has, appends what continues it, reloads on a gap", () => {
    expect(fitChunk(10, chunk(0, 10))).toBe("skip");
    expect(fitChunk(10, chunk(10, 15))).toBe("append");
    expect(fitChunk(10, chunk(12, 15))).toBe("gap");
    expect(fitChunk(10, chunk(5, 15))).toBe("gap");
  });
});

describe("logText", () => {
  it("joins head and tail, noting what was omitted between them", () => {
    expect(logText({ head: "all", tail: "", omitted: 0, end: 3 })).toBe("all");
    const cut = logText({ head: "start\n", tail: "latest", omitted: 2 * 1024 * 1024, end: 9 });
    expect(cut).toContain("start\n");
    expect(cut).toContain("2.0 MB omitted");
    expect(cut.endsWith("latest")).toBe(true);
  });
});
