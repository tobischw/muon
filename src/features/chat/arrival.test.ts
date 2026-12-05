import { describe, expect, it } from "vitest";
import type { TranscriptItem } from "@/store/agents";
import { arrivalOf } from "./arrival";

const user = (text: string): TranscriptItem => ({ kind: "user", turn: 1, text, attachments: [], key: "1", at: 0 });
const text: TranscriptItem = { kind: "text", text: "On it.", key: "2", at: 0 };

describe("arrivalOf", () => {
  it("sends a message you just wrote", () => {
    expect(arrivalOf(user("fix the build"), "thread", new Set())).toBe("send");
  });

  it("settles a message that was waiting in the queue", () => {
    expect(arrivalOf(user("also run the tests"), "thread", new Set(["also run the tests"]))).toBe("settle");
  });

  it("lets a subagent's task arrive like the rest of its work", () => {
    expect(arrivalOf(user("search the repo"), "subagent", new Set())).toBe("arrive");
  });

  it("lets the agent's own items arrive", () => {
    expect(arrivalOf(text, "thread", new Set())).toBe("arrive");
  });
});
