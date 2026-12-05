import { describe, expect, it } from "vitest";
import { hasSourceView, isTextKind, previewKind } from "./kind";

describe("previewKind", () => {
  it("classifies by extension, case-insensitively", () => {
    expect(previewKind("README.md")).toBe("markdown");
    expect(previewKind("public/index.HTML")).toBe("html");
    expect(previewKind("logo.svg")).toBe("svg");
    expect(previewKind("docs/flow.mmd")).toBe("mermaid");
    expect(previewKind("artifact:arch.Mermaid")).toBe("mermaid");
    expect(previewKind("artifact:shots/home.png")).toBe("image");
    expect(previewKind("src/main.rs")).toBe("code");
  });

  it("knows common binaries and tries everything else as text", () => {
    expect(previewKind("docs/spec.pdf")).toBe("binary");
    expect(previewKind("fonts/Inter.woff2")).toBe("binary");
    expect(previewKind("Makefile")).toBe("code");
    expect(previewKind("v1.2/notes")).toBe("code");
  });
});

describe("kind traits", () => {
  it("offers a source view only for rendered text", () => {
    expect(hasSourceView("html")).toBe(true);
    expect(hasSourceView("mermaid")).toBe(true);
    expect(hasSourceView("image")).toBe(false);
    expect(hasSourceView("binary")).toBe(false);
  });

  it("copies text kinds only", () => {
    expect(isTextKind("svg")).toBe(true);
    expect(isTextKind("binary")).toBe(false);
  });
});

describe("previewKind with extension mappings", () => {
  const mappings = [
    { extensions: ["mdc"], as: "markdown" as const },
    { extensions: ["stats.json"], as: "html" as const },
    { extensions: ["md", "png"], as: "code" as const },
  ];

  it("adds file types, matching the end of the file name", () => {
    expect(previewKind("docs/intro.MDC", mappings)).toBe("markdown");
    expect(previewKind("out/run.stats.json", mappings)).toBe("html");
    expect(previewKind("stats.json", mappings)).toBe("html");
    expect(previewKind("mystats.json", mappings)).toBe("code");
  });

  it("never takes over built-in kinds or binaries", () => {
    expect(previewKind("README.md", mappings)).toBe("markdown");
    expect(previewKind("logo.png", mappings)).toBe("image");
    expect(previewKind("doc.pdf", [{ extensions: ["pdf"], as: "html" }])).toBe("binary");
  });
});
