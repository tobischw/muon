import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "./agents";
import { failedNoticeKey } from "./retries";

const thread: AgentInfo = {
  id: "t1",
  parentId: null,
  rootId: "t1",
  projectId: "p1",
  kind: "thread",
  title: "t1",
  color: 0,
  options: { model: "claude-opus-5-5", effort: "high", mode: "autoEdit" },
  cwd: "/tmp",
  branch: null,
  forkedFrom: null,
  createdAt: 0,
};

function stream(...events: AgentEvent[]): Envelope[] {
  return events.map((event, i) => ({ seq: i + 1, agentId: "t1", at: i, event }));
}

const text = (text: string): AgentEvent => ({ type: "textDelta", text });
const thinking = (text: string): AgentEvent => ({ type: "thinkingDelta", text });
const retrying = (message: string, retryAt: number): AgentEvent => ({ type: "retrying", message, retryAt, offline: true });

// Step 1 said "Let me look." and called a tool; step 2 thought, wrote, and broke off.
const brokenStep: AgentEvent[] = [
  { type: "spawned", agent: thread },
  text("Let me look."),
  { type: "toolStarted", call: { id: "c1", name: "read_file", title: "Read a.ts", detail: null, childAgentId: null } },
  thinking("Hmm, "),
  thinking("the 🙂 case."),
  text("The fix is"),
  text(" to"),
  {
    type: "stepRestarted",
    reason: "The stream broke",
    discarded: [
      { kind: "thinking", length: "Hmm, the 🙂 case.".length },
      { kind: "text", length: "The fix is to".length },
    ],
  },
];

describe("restarted steps", () => {
  it("drop the step's partial thinking and text, and only that", () => {
    const state = applyEvents(initialAgentsState, stream(...brokenStep, thinking("Again."), text("Done.")));
    const items = state.agents.t1.transcript;
    expect(items.map((i) => i.kind)).toEqual(["text", "tool", "thinking", "text"]);
    expect(items[0]).toMatchObject({ text: "Let me look." });
    expect(items[2]).toMatchObject({ text: "Again." });
    expect(items[3]).toMatchObject({ text: "Done." });
  });

  it("drop only the restarted part of text that continued an earlier step", () => {
    // A paused turn's next step appends to the same text item.
    const state = applyEvents(
      initialAgentsState,
      stream(
        { type: "spawned", agent: thread },
        text("Searching."),
        text(" Found it"),
        { type: "stepRestarted", reason: "The stream broke", discarded: [{ kind: "text", length: " Found it".length }] },
      ),
    );
    expect(state.agents.t1.transcript).toMatchObject([{ kind: "text", text: "Searching." }]);
  });

  it("replay the same from a log whose deltas were merged", () => {
    // The engine's history and log merge consecutive deltas; the result must not change.
    const live = applyEvents(initialAgentsState, stream(...brokenStep));
    const merged = brokenStep.flatMap((event, i) => {
      const prev = brokenStep[i - 1];
      if (event.type === "thinkingDelta" && prev?.type === "thinkingDelta") return [];
      if (event.type === "textDelta" && prev?.type === "textDelta") return [];
      if (event.type === "thinkingDelta") return [thinking("Hmm, the 🙂 case.")];
      if (event.type === "textDelta" && event.text === "The fix is") return [text("The fix is to")];
      return [event];
    });
    const replayed = applyEvents(initialAgentsState, stream(...merged));
    expect(replayed.agents.t1.transcript.map(({ kind }) => kind)).toEqual(live.agents.t1.transcript.map(({ kind }) => kind));
    expect(replayed.agents.t1.transcript).toMatchObject([{ text: "Let me look." }, { kind: "tool" }]);
  });
});

describe("retry notices", () => {
  it("update in place while the step keeps failing", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        { type: "spawned", agent: thread },
        retrying("Connection refused", 1000),
        retrying("Connection refused", 3000),
        text("Partial"),
        { type: "stepRestarted", reason: "The stream broke", discarded: [{ kind: "text", length: 7 }] },
        retrying("The stream broke", 5000),
      ),
    );
    const items = state.agents.t1.transcript;
    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({ kind: "notice", message: "The stream broke", retryAt: 5000, key: "2" });
  });

  it("start over after the step got through", () => {
    const state = applyEvents(
      initialAgentsState,
      stream({ type: "spawned", agent: thread }, retrying("Connection refused", 1000), text("Hi"), retrying("Overloaded", 2000)),
    );
    expect(state.agents.t1.transcript.map((i) => i.kind)).toEqual(["notice", "text", "notice"]);
  });

  it("offer Retry on the notice a failed turn ended with", () => {
    const failed = applyEvents(
      initialAgentsState,
      stream(
        { type: "spawned", agent: thread },
        { type: "userMessage", turn: 1, text: "Fix it", attachments: [] },
        { type: "status", status: "thinking", activity: "Thinking" },
        { type: "notice", message: "couldn't reach Anthropic for 5 min" },
        { type: "status", status: "failed", activity: "couldn't reach Anthropic for 5 min" },
        { type: "checkpoint", turn: 1, sha: "abc" },
      ),
    );
    expect(failedNoticeKey(failed.agents.t1)).toBe("4");
    const retried = applyEvents(failed, [{ seq: 7, agentId: "t1", at: 7, event: { type: "status", status: "thinking", activity: "Thinking" } }]);
    expect(failedNoticeKey(retried.agents.t1)).toBeNull();
  });
});
