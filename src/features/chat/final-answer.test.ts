import { describe, expect, it } from "vitest";
import type { TranscriptItem } from "@/store/agents";
import { finalAnswers } from "./final-answer";

let n = 0;
const meta = () => ({ key: `k${++n}`, at: 0 });
const user = (): TranscriptItem => ({ kind: "user", text: "Do it", turn: 1, ...meta() }) as TranscriptItem;
const text = (t = "Here it is."): TranscriptItem => ({ kind: "text", text: t, ...meta() }) as TranscriptItem;
const thinking = (): TranscriptItem => ({ kind: "thinking", text: "hm", ...meta() }) as TranscriptItem;
const tool = (): TranscriptItem => ({ kind: "tool", call: { id: "c", name: "bash", title: "ls", detail: null, childAgentId: null }, result: null, ...meta() }) as TranscriptItem;
const turnEnd = (): TranscriptItem => ({ kind: "turnEnd", turn: 1, ms: 10, ...meta() }) as TranscriptItem;
const checkpoint = (): TranscriptItem => ({ kind: "checkpoint", turn: 1, sha: "abc", ...meta() }) as TranscriptItem;

const keysOf = (items: TranscriptItem[]) => [...finalAnswers(items).keys()];

describe("finalAnswers", () => {
  it("marks the last prose of each finished turn", () => {
    const first = text("Interim.");
    const answer = text();
    const items = [user(), first, tool(), answer, thinking(), checkpoint(), turnEnd()];
    expect(keysOf(items)).toEqual([answer.key]);
  });

  it("marks nothing while the turn is still running", () => {
    expect(keysOf([user(), text()])).toEqual([]);
  });

  it("marks nothing when the turn ended on a step instead of prose", () => {
    expect(keysOf([user(), text(), tool(), turnEnd()])).toEqual([]);
  });

  it("pairs one answer per turn with the message that asked", () => {
    const q1 = user();
    const a = text("One.");
    const q2 = user();
    const b = text("Two.");
    const answers = finalAnswers([q1, a, turnEnd(), q2, b, turnEnd()]);
    expect([...answers.keys()]).toEqual([a.key, b.key]);
    expect(answers.get(a.key)).toBe(q1);
    expect(answers.get(b.key)).toBe(q2);
  });
});
