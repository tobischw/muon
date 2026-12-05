import { describe, expect, it } from "vitest";
import { tokenLines, tokenize } from "./tokenize";

const kinds = (code: string, language?: string) => tokenize(code, language).map((t) => [t.kind, t.text]);

describe("tokenize", () => {
  it("round-trips the text", () => {
    const code = 'const a = "x\\"y"; // done\n/* block\n */ let b = 0x1f;';
    expect(tokenize(code, "ts").map((t) => t.text).join("")).toBe(code);
  });

  it("finds keywords, strings, numbers and comments", () => {
    expect(kinds('let x = "hi"; // note', "ts")).toEqual([
      ["keyword", "let"],
      ["text", " x "],
      ["punct", "="],
      ["text", " "],
      ["string", '"hi"'],
      ["punct", ";"],
      ["text", " "],
      ["comment", "// note"],
    ]);
    expect(kinds("1.5e3", "ts")).toEqual([["number", "1.5e3"]]);
  });

  it("uses the language's comment marker and keywords", () => {
    expect(kinds("def f(): # x", "py")[0]).toEqual(["keyword", "def"]);
    expect(kinds("# x", "sh")).toEqual([["comment", "# x"]]);
    expect(kinds("fn", "rust")).toEqual([["keyword", "fn"]]);
  });

  it("treats an unknown language as plain C-like text", () => {
    expect(kinds("let // c", "made-up")).toEqual([["text", "let "], ["comment", "// c"]]);
  });

  it("ends a plain string at the line end", () => {
    expect(kinds('"open\nnext', "ts")[0]).toEqual(["string", '"open']);
  });
});

describe("tokenLines", () => {
  it("splits multi-line tokens across lines", () => {
    const lines = tokenLines("a /* one\ntwo */ b\n", "ts");
    expect(lines).toHaveLength(2);
    expect(lines[0]).toEqual([{ kind: "text", text: "a " }, { kind: "comment", text: "/* one" }]);
    expect(lines[1]).toEqual([{ kind: "comment", text: "two */" }, { kind: "text", text: " b" }]);
  });

  it("keeps blank lines", () => {
    expect(tokenLines("a\n\nb")).toEqual([[{ kind: "text", text: "a" }], [], [{ kind: "text", text: "b" }]]);
  });
});
