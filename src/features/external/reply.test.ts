import { describe, expect, it } from "vitest";
import { participantOf, replyNote } from "./reply";

describe("replyNote", () => {
  it("says what happened, plainly", () => {
    expect(replyNote("River", "replying", null)).toBe("River is replying…");
    expect(replyNote("River", "replying", null, true)).toBe("Waiting for your answer about files");
    expect(replyNote("River", "done", null)).toBeNull();
    expect(replyNote("River", "failed", "couldn't connect")).toBe("River couldn't answer: couldn't connect");
    expect(replyNote("River", "inputRequired", null)).toBe("River asked a question. Mention @River to answer.");
  });
});

describe("participantOf", () => {
  it("falls back to the id's last part", () => {
    expect(participantOf({}, "acme.river/river").name).toBe("river");
  });
});
