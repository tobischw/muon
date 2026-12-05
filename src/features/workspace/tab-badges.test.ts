import { describe, expect, it } from "vitest";
import { initialAgentsState, type AgentState, type AgentsState } from "@/store/agents";
import { JUST_FINISHED_MS, justFinished } from "./tab-badges";

const now = 1_000_000_000;
function agent(id: string, fields: { kind?: string; status?: string; endedAt?: number | null; archived?: boolean; projectId?: string }): AgentState {
  return {
    info: { id, rootId: id, projectId: fields.projectId ?? "p", kind: fields.kind ?? "thread" },
    status: fields.status ?? "idle",
    endedAt: fields.endedAt === undefined ? now - 60_000 : fields.endedAt,
    archived: fields.archived ?? false,
  } as unknown as AgentState;
}
const state = (...agents: AgentState[]): AgentsState => ({ ...initialAgentsState, agents: Object.fromEntries(agents.map((a) => [a.info.id, a])), lastSeq: 1 });

describe("justFinished", () => {
  it("counts threads that ended recently in this project", () => {
    expect(justFinished(state(agent("a", {}), agent("b", { projectId: "q" })), "p", now)).toBe(1);
  });

  it("leaves out running, failed, Done, old, never-run threads and subagents", () => {
    const s = state(
      agent("running", { status: "working" }),
      agent("failed", { status: "failed" }),
      agent("done", { archived: true }),
      agent("old", { endedAt: now - JUST_FINISHED_MS - 1 }),
      agent("fresh", { endedAt: null }),
      agent("sub", { kind: "subagent" }),
    );
    expect(justFinished(s, "p", now)).toBe(0);
  });
});
