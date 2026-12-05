import { describe, expect, it } from "vitest";
import { tidyTranscript } from "@/features/chat/tidy/groups";
import type { ExternalReplyStatus } from "@/lib/protocol";
import type { TranscriptItem } from "@/store/agents";
import { ASK_EXTERNAL_TOOL, askedByLabel, exchangeRuns, isAskRow } from "./exchanges";

let seq = 0;
const meta = () => ({ key: String(++seq), at: seq });

const user = (): TranscriptItem => ({ kind: "user", turn: 1, text: "Work it out with Mika", attachments: [], ...meta() });
const text = (body: string): TranscriptItem => ({ kind: "text", text: body, ...meta() });

function ask(ok: boolean | null = true): TranscriptItem {
  const m = meta();
  const id = `c${m.key}`;
  return {
    kind: "tool",
    call: { id, name: ASK_EXTERNAL_TOOL, title: "Ask Mika", detail: "Who owns billing?", childAgentId: null },
    result: ok === null ? null : { callId: id, ok, summary: "", output: "", patch: null, images: [] },
    finishedAt: ok === null ? null : m.at,
    ...m,
  };
}

function reply(status: ExternalReplyStatus | "replying" = "done", participantId = "x/mika", byAgent = true): TranscriptItem {
  return {
    kind: "external",
    messageId: `x${seq}`,
    participantId,
    text: "Dana does.",
    status,
    error: null,
    sent: [],
    skipped: [],
    received: [],
    fileRequests: [],
    ...(byAgent ? { question: { agentId: "t1", text: "Who owns billing?", sharesThread: true } } : {}),
    ...meta(),
  };
}

const names = (id: string) => ({ "x/mika": "Mika", "x/river": "River" })[id] ?? id;

describe("agent-started exchanges", () => {
  it("hides the call row unless it failed", () => {
    expect(isAskRow(ask(true))).toBe(true);
    expect(isAskRow(ask(null))).toBe(true);
    expect(isAskRow(ask(false))).toBe(false);
  });

  it("labels who asked", () => {
    expect(askedByLabel(null)).toBe("Asked by the agent");
    expect(askedByLabel("Billing research")).toBe("Asked by Billing research");
  });

  it("folds two or more finished exchanges in a row", () => {
    const items = [user(), ask(), reply(), text("And the deadline?"), ask(), reply("done", "x/river"), text("Here's what they said.")];
    expect(exchangeRuns(items, names)).toEqual([{ start: 1, end: 5, label: "Agent ↔ Mika, River", count: "4 messages" }]);
  });

  it("leaves a single exchange, one still replying, and the user's own mentions alone", () => {
    expect(exchangeRuns([user(), ask(), reply()], names)).toEqual([]);
    expect(exchangeRuns([reply(), reply("replying")], names)).toEqual([]);
    expect(exchangeRuns([reply("done", "x/mika", false), reply("done", "x/mika", false)], names)).toEqual([]);
    // Longer prose in between is an explanation, and splits the run.
    expect(exchangeRuns([reply(), text("x".repeat(400)), reply()], names)).toEqual([]);
  });

  it("shows in a thread's tidy transcript as one group, without the call rows", () => {
    const items = [user(), ask(), reply(), ask(), reply(), text("Done.")];
    const entries = tidyTranscript(items, [], { auto: true, externalNames: names });
    expect(entries.map((e) => (e.kind === "group" ? `group:${e.group.label}:${e.group.count}` : e.item.kind))).toEqual([
      "user",
      "group:Agent ↔ Mika:4 messages",
      "text",
    ]);
    // A subagent's transcript keeps its calls; replies show in the thread.
    expect(tidyTranscript(items, [], { auto: true }).length).toBe(items.length);
  });
});
