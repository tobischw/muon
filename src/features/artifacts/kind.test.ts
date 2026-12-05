import { describe, expect, it } from "vitest";
import { artifactKind, artifactLabel, isScreenshotArtifact } from "./kind";

describe("artifactKind", () => {
  it("classifies by extension, case-insensitively", () => {
    expect(artifactKind("artifact:plan.md")).toBe("markdown");
    expect(artifactKind("artifact:mockup.HTML")).toBe("html");
    expect(artifactKind("artifact:logo.svg")).toBe("svg");
    expect(artifactKind("artifact:shots/home.png")).toBe("image");
    expect(artifactKind("artifact:script.py")).toBe("code");
  });

  it("treats files without an extension as code", () => {
    expect(artifactKind("artifact:notes")).toBe("code");
    expect(artifactKind("artifact:v1.2/notes")).toBe("code");
  });
});

describe("artifactLabel", () => {
  it("drops the prefix", () => {
    expect(artifactLabel("artifact:shots/home.png")).toBe("shots/home.png");
  });
});

describe("isScreenshotArtifact", () => {
  it("recognizes the screenshot tool's folder", () => {
    expect(isScreenshotArtifact("artifact:screenshots/settings-2.png")).toBe(true);
    expect(isScreenshotArtifact("artifact:shots/home.png")).toBe(false);
  });
});
