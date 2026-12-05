import { describe, expect, it } from "vitest";
import { lastVisibleLine, stripAnsi } from "./ansi";

describe("stripAnsi", () => {
  it("removes colors, cursor moves and OSC sequences", () => {
    expect(stripAnsi("\x1b[32m➜\x1b[39m  Local:   http://localhost:\x1b[1m5173\x1b[22m/")).toBe("➜  Local:   http://localhost:5173/");
    expect(stripAnsi("\x1b[2K\x1b[1Gdone")).toBe("done");
    expect(stripAnsi("\x1b]0;title\x07text")).toBe("text");
  });
});

describe("lastVisibleLine", () => {
  it("is the last line with visible text", () => {
    expect(lastVisibleLine("one\ntwo\n\n")).toBe("two");
    expect(lastVisibleLine("\x1b[0m\n  \n")).toBeNull();
  });

  it("keeps what a carriage return last wrote, like a progress bar", () => {
    expect(lastVisibleLine("building 10%\rbuilding 90%\r")).toBe("building 90%");
  });
});
