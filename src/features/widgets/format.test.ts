import { describe, expect, it } from "vitest";
import { changeDirection, formatReading, framesInApp, iframeSandbox, isWebUrl, previewHeight, previewUrl, progressPercent } from "./format";

describe("changeDirection", () => {
  it("reads the leading sign or arrow", () => {
    expect(changeDirection("+3.2%")).toBe("up");
    expect(changeDirection(" ↑ 12")).toBe("up");
    expect(changeDirection("-4ms")).toBe("down");
    expect(changeDirection("−4ms")).toBe("down");
    expect(changeDirection("0%")).toBe("flat");
    expect(changeDirection("")).toBe("flat");
  });
});

describe("progressPercent", () => {
  it("clamps to 0–100 and survives junk", () => {
    expect(progressPercent(0.426)).toBe(43);
    expect(progressPercent(1.5)).toBe(100);
    expect(progressPercent(-1)).toBe(0);
    expect(progressPercent(Number.NaN)).toBe(0);
  });
});

describe("previewUrl", () => {
  it("loads web and localhost targets, leaves paths alone", () => {
    expect(previewUrl("https://example.com")).toBe("https://example.com");
    expect(previewUrl("localhost:5173/app")).toBe("http://localhost:5173/app");
    expect(previewUrl("127.0.0.1:8080")).toBe("http://127.0.0.1:8080");
    expect(previewUrl("dist/index.html")).toBeNull();
    expect(previewUrl("artifact:report.html")).toBeNull();
    expect(previewUrl("localhost.html")).toBeNull();
  });

  it("tells web images from paths", () => {
    expect(isWebUrl("HTTP://x.dev/a.png")).toBe(true);
    expect(isWebUrl("shots/a.png")).toBe(false);
  });
});

describe("previewHeight", () => {
  it("defaults and clamps", () => {
    expect(previewHeight(null)).toBe(320);
    expect(previewHeight(40)).toBe(120);
    expect(previewHeight(5000)).toBe(800);
    expect(previewHeight(480.4)).toBe(480);
  });
});

describe("framesInApp", () => {
  it("frames local dev servers only", () => {
    expect(framesInApp("http://localhost:5173/")).toBe(true);
    expect(framesInApp("http://127.0.0.1:3000/a")).toBe(true);
    expect(framesInApp("http://0.0.0.0:8080")).toBe(true);
    expect(framesInApp("https://localhost:8443/")).toBe(true);
    expect(framesInApp("https://example.com/")).toBe(false);
    expect(framesInApp("http://localhost.evil.com/")).toBe(false);
    expect(framesInApp("https://127.0.0.1/")).toBe(false);
    expect(framesInApp("not a url")).toBe(false);
  });
});

describe("iframeSandbox", () => {
  it("keeps other origins, but never the app's own", () => {
    expect(iframeSandbox("http://localhost:5173/", "http://localhost:1420")).toContain("allow-same-origin");
    expect(iframeSandbox("http://localhost:1420/x", "http://localhost:1420")).not.toContain("allow-same-origin");
  });
});

describe("formatReading", () => {
  it("spaces word units, not symbols", () => {
    expect(formatReading(40, "%")).toBe("40%");
    expect(formatReading(3, "GB")).toBe("3 GB");
    expect(formatReading(7, null)).toBe("7");
  });
});
