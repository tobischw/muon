import { describe, expect, it } from "vitest";
import { inputQueue } from "./input-queue";

/** A send whose requests finish only when told to. */
function controlledSend() {
  const sent: string[] = [];
  const finish: (() => void)[] = [];
  const send = (text: string) =>
    new Promise<void>((resolve) => {
      sent.push(text);
      finish.push(resolve);
    });
  return { sent, send, finishNext: async () => (finish.shift()?.(), await Promise.resolve(), await Promise.resolve()) };
}

describe("inputQueue", () => {
  it("sends one request at a time, batching what's typed meanwhile", async () => {
    const { sent, send, finishNext } = controlledSend();
    const type = inputQueue(send, () => {});
    type("l");
    type("s");
    type("\r");
    expect(sent).toEqual(["l"]);
    await finishNext();
    expect(sent).toEqual(["l", "s\r"]);
    await finishNext();
    type("x");
    expect(sent).toEqual(["l", "s\r", "x"]);
  });

  it("reports a failed send and carries on", async () => {
    const errors: unknown[] = [];
    const sent: string[] = [];
    const type = inputQueue(async (text) => {
      sent.push(text);
      if (text === "bad") throw new Error("gone");
    }, (err) => errors.push(err));
    type("bad");
    await Promise.resolve();
    type("ok");
    await new Promise((r) => setTimeout(r, 0));
    expect(sent).toEqual(["bad", "ok"]);
    expect(errors).toHaveLength(1);
  });
});
