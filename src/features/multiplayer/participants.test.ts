import { describe, expect, it } from "vitest";
import type { TranscriptItem } from "@/store/agents";
import { participantsOf } from "./participants";

const said = (turn: number, by?: string): TranscriptItem => ({ kind: "user", key: `u${turn}`, at: turn, turn, text: "hi", attachments: [], ...(by ? { by } : {}) });

describe("participantsOf", () => {
  it("lists everyone who wrote, once, in the order they first did", () => {
    const agent = { transcript: [said(1, "m_ana"), said(2, "m_sam"), said(3, "m_ana")], loops: {} };
    expect(participantsOf(agent, "m_tobi")).toEqual(["m_ana", "m_sam"]);
  });

  it("counts a message without an author as the host's own user", () => {
    const agent = { transcript: [said(1), said(2, "m_ana")], loops: {} };
    expect(participantsOf(agent, "m_tobi")).toEqual(["m_tobi", "m_ana"]);
    expect(participantsOf(agent, undefined)).toEqual(["m_ana"]);
  });

  it("includes whoever ran a turn, after whoever wrote it", () => {
    const agent = { transcript: [said(1, "m_ana"), said(2, "m_tobi")], loops: { 1: "m_kim", 2: "m_ana" } };
    expect(participantsOf(agent, "m_tobi")).toEqual(["m_ana", "m_kim", "m_tobi"]);
  });

  it("is empty for a thread nobody has written in", () => {
    expect(participantsOf({ transcript: [], loops: {} }, "m_tobi")).toEqual([]);
  });
});
