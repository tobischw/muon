import { describe, expect, it } from "vitest";
import { parseMessage } from "./message-text";

describe("parseMessage", () => {
  it("leaves plain text, including Markdown-looking characters, alone", () => {
    expect(parseMessage("fix *this* # now")).toEqual([{ kind: "text", text: "fix *this* # now" }]);
  });

  it("finds inline code", () => {
    expect(parseMessage("run `pnpm test` then `cargo test`")).toEqual([
      { kind: "text", text: "run " },
      { kind: "code", text: "pnpm test" },
      { kind: "text", text: " then " },
      { kind: "code", text: "cargo test" },
    ]);
  });

  it("keeps a lone backtick as typed", () => {
    expect(parseMessage("a ` b")).toEqual([{ kind: "text", text: "a ` b" }]);
  });

  it("finds fenced blocks with their language, even unclosed ones", () => {
    expect(parseMessage("see\n```ts\nconst a = 1;\n```\nok")).toEqual([
      { kind: "text", text: "see\n" },
      { kind: "block", text: "const a = 1;", language: "ts" },
      { kind: "text", text: "\nok" },
    ]);
    expect(parseMessage("```\nhalf")).toEqual([{ kind: "block", text: "half", language: null }]);
  });
});
