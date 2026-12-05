import { describe, expect, it } from "vitest";
import type { AgentKind, AgentStatus, Outcome } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { showsActivity } from "./activity";

function agent(kind: AgentKind, status: AgentStatus, outcome: Outcome | null = null): AgentState {
  return { info: { kind }, status, activity: null, outcome, pendingPermission: null, pendingQuestion: null } as AgentState;
}

const answered: Outcome = { kind: "done", summary: "Answer: it's in site/" };

describe("showsActivity", () => {
  it("leaves out a line that only names a settled status", () => {
    expect(showsActivity(agent("thread", "idle"), true)).toBe(false);
    expect(showsActivity(agent("thread", "done"), true)).toBe(false);
    expect(showsActivity(agent("thread", "cancelled"), true)).toBe(false);
  });

  it("keeps live agents' lines, even before they say what they're doing", () => {
    expect(showsActivity(agent("thread", "working"), false)).toBe(true);
    expect(showsActivity(agent("subagent", "thinking"), false)).toBe(true);
  });

  it("shows a thread's summary and a failure always", () => {
    expect(showsActivity(agent("thread", "done", answered), false)).toBe(true);
    expect(showsActivity(agent("subagent", "failed", { kind: "failed", error: "boom" }), false)).toBe(true);
  });

  it("shows a finished subagent's answer only while its thread is open", () => {
    expect(showsActivity(agent("subagent", "done", answered), false)).toBe(false);
    expect(showsActivity(agent("subagent", "done", answered), true)).toBe(true);
  });
});
