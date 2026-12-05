import { describe, expect, it } from "vitest";
import { SAMPLE_REPLY } from "../transcript-fixture";
import { markdownBlocks } from "./markdown-blocks";

describe("markdownBlocks", () => {
  it("splits at blank lines between top-level blocks", () => {
    expect(markdownBlocks("# Title\n\nFirst para\nstill first\n\n\nSecond")).toEqual(["# Title", "First para\nstill first", "Second"]);
  });

  it("keeps fenced code whole, blank lines and all", () => {
    const code = "```ts\nconst a = 1;\n\nconst b = 2;\n```";
    expect(markdownBlocks(`Before\n\n${code}\n\nAfter`)).toEqual(["Before", code, "After"]);
    // A fence still open (it's being streamed) keeps the rest with it.
    expect(markdownBlocks("Before\n\n~~~\na\n\nb")).toEqual(["Before", "~~~\na\n\nb"]);
  });

  it("keeps loose lists and indented continuations together", () => {
    expect(markdownBlocks("- a\n\n- b\n\n  more about b\n\nAfter")).toEqual(["- a\n\n- b\n\n  more about b", "After"]);
    expect(markdownBlocks("1. a\n\n2. b")).toEqual(["1. a\n\n2. b"]);
  });

  it("doesn't split text with reference definitions", () => {
    const text = "See [the docs][1].\n\n[1]: https://example.com";
    expect(markdownBlocks(text)).toEqual([text]);
  });

  it("gives back the text when joined", () => {
    expect(markdownBlocks(SAMPLE_REPLY).join("\n\n")).toBe(SAMPLE_REPLY);
    expect(markdownBlocks("")).toEqual([""]);
    expect(markdownBlocks("one line")).toEqual(["one line"]);
  });
});
