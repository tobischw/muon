import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, ProblemReport } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import { isUnattended, problemLine, problemsIn, problemsInLatestRun, problemsLine } from "./problems";

const OPTIONS = { model: "m", effort: "low", mode: "autoEdit" } as const;
const KEY: ProblemReport = { summary: "The staging key is rejected", details: "401", kind: "environment" };

let seq = 0;
function envelope(agentId: string, event: AgentEvent, at = 1): Envelope {
  return { seq: ++seq, agentId, at, event };
}

function spawned(id: string, parentId: string | null = null, createdAt = 1): Envelope {
  const info: AgentInfo = {
    id,
    parentId,
    rootId: parentId ?? id,
    projectId: "p1",
    kind: parentId ? "subagent" : "thread",
    title: id,
    color: 0,
    options: OPTIONS,
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt,
  };
  return envelope(id, { type: "spawned", agent: info }, createdAt);
}

function run(id: string, createdAt: number): Envelope[] {
  return [
    spawned(id, null, createdAt),
    envelope(id, {
      type: "scheduled",
      schedule: {
        prompt: "Deploy",
        trigger: [{ type: "at", time: createdAt }],
        state: "fired",
        base: { threadId: null, branch: "main" },
        recurring: { scheduleId: "r1", title: "Nightly deploy" },
      },
    }),
  ];
}

const reported = (agentId: string, report = KEY) => envelope(agentId, { type: "problemReported", report });

describe("problem reports", () => {
  it("show in the transcript and count for the whole thread", () => {
    const state = applyEvents(initialAgentsState, [spawned("t1"), spawned("s1", "t1"), spawned("t2"), reported("t1"), reported("s1")]);
    expect(state.agents.s1.transcript.at(-1)).toMatchObject({ kind: "problem", report: KEY });
    expect(problemsIn(state.agents, "t1")).toBe(2);
    expect(problemsIn(state.agents, "t2")).toBe(0);
  });

  it("mark a recurring schedule by its latest run only", () => {
    const state = applyEvents(initialAgentsState, [...run("t1", 1), reported("t1"), ...run("t2", 2)]);
    expect(problemsInLatestRun(state.agents, "r1")).toBe(0);
    const later = applyEvents(state, [reported("t2"), reported("t2")]);
    expect(problemsInLatestRun(later.agents, "r1")).toBe(2);
    expect(problemsInLatestRun(later.agents, "r2")).toBe(0);
  });

  it("notify only from runs nobody watches", () => {
    const state = applyEvents(initialAgentsState, [spawned("t1"), ...run("t2", 2)]);
    expect(isUnattended(state.agents.t1)).toBe(false);
    expect(isUnattended(state.agents.t2)).toBe(true);
  });

  it("read plainly", () => {
    expect(problemsLine(1)).toBe("1 problem reported");
    expect(problemsLine(3)).toBe("3 problems reported");
    expect(problemLine(KEY)).toBe("Environment problem: The staging key is rejected");
    expect(problemLine({ summary: "Unclear" })).toBe("Problem: Unclear");
  });
});
