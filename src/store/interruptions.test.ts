import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "./agents";
import { resumableNoticeKey } from "./interruptions";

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

function stateAfter(events: AgentEvent[], info: AgentInfo = thread) {
  const envelopes: Envelope[] = [{ type: "spawned", agent: info } as AgentEvent, ...events].map((event, i) => ({
    seq: i + 1,
    agentId: info.id,
    at: i,
    event,
  }));
  return applyEvents(initialAgentsState, envelopes).agents[info.id];
}

const status = (s: "thinking" | "idle" | "interrupted"): AgentEvent => ({ type: "status", status: s, activity: null });

// Turn 1 was running a tool when Muon closed; the next launch said so.
const cutOff: AgentEvent[] = [
  { type: "userMessage", turn: 1, text: "Build it" },
  status("thinking"),
  { type: "toolStarted", call: { id: "c1", name: "bash", title: "Run tests", detail: null, childAgentId: null } },
  status("interrupted"),
  { type: "turnInterrupted", message: "Interrupted when Muon quit" },
];

describe("resumableNoticeKey", () => {
  it("is the interrupted notice while it's the thread's latest state", () => {
    expect(resumableNoticeKey(stateAfter(cutOff))).toBe("6");
  });

  it("looks past other notices that came after it", () => {
    const later: AgentEvent = { type: "approvalsPending", message: "An MCP server needs approval" };
    expect(resumableNoticeKey(stateAfter([...cutOff, later]))).toBe("6");
  });

  it("is gone once the thread runs again", () => {
    expect(resumableNoticeKey(stateAfter([...cutOff, status("thinking")]))).toBeNull();
    const done = [...cutOff, status("thinking"), { type: "textDelta", text: "Done." } as AgentEvent, status("idle")];
    expect(resumableNoticeKey(stateAfter(done))).toBeNull();
  });

  it("is gone once the user writes", () => {
    const typed: AgentEvent = { type: "userMessage", turn: 2, text: "Keep going" };
    expect(resumableNoticeKey(stateAfter([...cutOff, typed]))).toBeNull();
  });

  it("is null for plain notices and for subagents", () => {
    const failed: AgentEvent[] = [status("interrupted"), { type: "notice", message: "Something broke" }];
    expect(resumableNoticeKey(stateAfter(failed))).toBeNull();
    const sub: AgentInfo = { ...thread, id: "s1", parentId: "t1", kind: "subagent" };
    expect(resumableNoticeKey(stateAfter(cutOff, sub))).toBeNull();
  });
});
