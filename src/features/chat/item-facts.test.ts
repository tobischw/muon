import { describe, expect, it } from "vitest";
import type { Envelope } from "@/lib/protocol";
import { applyEvent, type AgentsState } from "@/store/agents";
import { itemFacts, transcriptFacts } from "./item-facts";
import { FIXTURE_AGENT, nextDelta, streamingThread } from "./transcript-fixture";

const facts = (state: AgentsState) => {
  const agent = state.agents[FIXTURE_AGENT];
  const shared = transcriptFacts(agent);
  return agent.transcript.map((item) => ({ item, facts: itemFacts(item, shared) }));
};

const event = (state: AgentsState, e: Envelope["event"]): AgentsState =>
  applyEvent(state, { seq: state.lastSeq + 1, agentId: FIXTURE_AGENT, at: state.lastSeq + 1, event: e });

describe("itemFacts", () => {
  it("gives every earlier row the same item and equal facts after a streamed delta", () => {
    const before = streamingThread(5);
    const after = applyEvent(before, nextDelta(before));
    const [was, now] = [facts(before), facts(after)];
    expect(now).toHaveLength(was.length);
    for (let i = 0; i < was.length - 1; i++) {
      expect(now[i].item).toBe(was[i].item);
      expect(now[i].facts).toEqual(was[i].facts);
    }
    expect(now.at(-1)!.item).not.toBe(was.at(-1)!.item);
  });

  it("marks each turn's answer with the message it answers", () => {
    const rows = facts(streamingThread(2));
    const answers = rows.filter((r) => r.facts.isAnswer);
    expect(answers.map((r) => r.item.kind)).toEqual(["text", "text"]);
    expect(answers.map((r) => r.facts.question?.text)).toEqual(["Question 1: can you tidy the parser?", "Question 2: can you tidy the parser?"]);
  });

  it("marks thinking live only while it's the newest item and the agent thinks", () => {
    let state = event(streamingThread(1), { type: "thinkingDelta", text: "Hmm" });
    state = event(state, { type: "status", status: "thinking", activity: null });
    expect(facts(state).at(-1)!.facts.live).toBe(true);
    state = event(state, { type: "textDelta", text: "Done." });
    expect(facts(state).find((r) => r.item.kind === "thinking")!.facts.live).toBe(false);
  });

  it("numbers runs of a resumed subagent", () => {
    const call = (id: string) => ({ id, name: "task", title: "Explore", detail: null, childAgentId: "s1" });
    let state = event(streamingThread(0), { type: "toolStarted", call: call("a") });
    state = event(state, { type: "toolStarted", call: call("b") });
    expect(facts(state).flatMap((r) => (r.item.kind === "tool" && r.item.call.childAgentId ? [r.facts.run] : []))).toEqual([1, 2]);
  });
});
