import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "./agents";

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

function transcript(...events: AgentEvent[]) {
  const envelopes: Envelope[] = [{ type: "spawned", agent: thread } as AgentEvent, ...events].map((event, i) => ({
    seq: i + 1,
    agentId: "t1",
    at: i,
    event,
  }));
  return applyEvents(initialAgentsState, envelopes).agents.t1.transcript;
}

const blog = { url: "https://blog.rust-lang.org/", title: "Rust Blog" };
const guide = { url: "https://doc.rust-lang.org/edition-guide/" };

describe("citations", () => {
  it("mark where in the answer they were cited, and the text goes on in the same item", () => {
    const items = transcript(
      { type: "textDelta", text: "Rust 2027 is next." },
      { type: "cited", sources: [blog] },
      { type: "textDelta", text: " See the guide." },
      { type: "cited", sources: [guide] },
    );
    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({
      kind: "text",
      text: "Rust 2027 is next. See the guide.",
      citations: [
        { at: 18, sources: [blog] },
        { at: 33, sources: [guide] },
      ],
    });
  });

  it("attach to the answer before a search row that came after it", () => {
    const items = transcript(
      { type: "textDelta", text: "It ships in 2027." },
      { type: "toolStarted", call: { id: "s1", name: "web_search", title: "Searched: rust", detail: null, childAgentId: null } },
      { type: "cited", sources: [blog] },
    );
    expect(items[0]).toMatchObject({ kind: "text", citations: [{ at: 17, sources: [blog] }] });
  });

  it("are dropped when the user spoke since the last answer", () => {
    const items = transcript(
      { type: "textDelta", text: "Earlier." },
      { type: "userMessage", turn: 2, text: "And now?" },
      { type: "cited", sources: [blog] },
    );
    expect(items[0]).not.toHaveProperty("citations");
  });
});
