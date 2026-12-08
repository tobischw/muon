import { describe, expect, it } from "vitest";
import type { AgentKind, AgentStatus, Outcome } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { activityLine, showsActivity } from "./activity";

function agent(kind: AgentKind, status: AgentStatus, outcome: Outcome | null = null): AgentState {
  return { info: { kind }, status, activity: null, outcome, pendingPermission: null, pendingQuestion: null } as AgentState;
}

const answered: Outcome = { kind: "done", summary: "Answer: it's in site/" };

describe("activityLine", () => {
  const running = (title: string, detail: string, description?: string) =>
    ({ kind: "tool", key: title, at: 0, call: { id: title, name: "bash", title, detail, childAgentId: null, description }, result: null, finishedAt: null }) as const;
  const working = (activity: string, transcript: AgentState["transcript"]) => ({ ...agent("thread", "working"), activity, transcript }) as AgentState;

  it("says a running command as its row does", () => {
    const command = running("Run git status --short; git log --oneline -3", "git status --short; git log --oneline -3");
    expect(activityLine(working("Run git status --short; git log --oneline -3", [command]))).toBe("Check repo status");
    expect(activityLine(working("Run git status --short; git log --oneline -3 +1 more", [command, running("Run ls", "ls")]))).toBe("Check repo status +1 more");
  });

  it("keeps the engine's words when they're already the agent's", () => {
    const described = running("Run pnpm test", "pnpm test", "Run the UI tests");
    expect(activityLine(working("Run the UI tests", [described]))).toBe("Run the UI tests");
    expect(activityLine(working("Searching the web", []))).toBe("Searching the web");
  });
});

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
