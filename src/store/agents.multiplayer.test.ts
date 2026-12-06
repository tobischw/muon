import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, applyProjectItem, applySnapshot, initialAgentsState } from "./agents";

const ANA = "m_anaqzv7hx2w6pe3n";
const SAM = "m_samqzv7hx2w6pe3n";

function info(id: string): AgentInfo {
  return {
    id,
    parentId: null,
    rootId: id,
    projectId: "p_shop",
    kind: "thread",
    title: id,
    color: 0,
    options: { model: "claude-opus-5-5", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

type Line = [AgentEvent, { by?: string; loop?: string }?];

function stream(...lines: Line[]): Envelope[] {
  return lines.map(([event, who], i) => ({ seq: i + 1, agentId: "t1", at: i, event, ...who }));
}

const spawned: Line = [{ type: "spawned", agent: info("t1") }];

describe("shared threads", () => {
  it("keeps who wrote each message and who queued each waiting one", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        spawned,
        [{ type: "userMessage", turn: 1, text: "add tax" }, { by: ANA }],
        [{ type: "messageQueued", messageId: "q1", text: "and round", mode: "queue" }, { by: SAM }],
        [{ type: "userMessage", turn: 2, text: "mine" }],
      ),
    );
    const agent = state.agents.t1;
    expect(agent.transcript.filter((i) => i.kind === "user").map((i) => ("by" in i ? i.by : undefined))).toEqual([ANA, undefined]);
    expect(agent.queued[0].by).toBe(SAM);
  });

  it("notes whose Muon ran each turn from the first event that says", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        spawned,
        [{ type: "userMessage", turn: 1, text: "hi" }, { by: ANA }],
        [{ type: "textDelta", text: "Hel" }, { loop: ANA }],
        [{ type: "turnTakenOver", turn: 1, from: ANA, to: SAM }, { by: SAM }],
        [{ type: "textDelta", text: "lo" }, { loop: SAM }],
        [{ type: "userMessage", turn: 2, text: "on the host" }],
        [{ type: "textDelta", text: "ok" }],
      ),
    );
    expect(state.agents.t1.loops).toEqual({ 1: ANA });
    expect(state.agents.t1.transcript.some((i) => i.kind === "turnTakenOver")).toBe(true);
  });

  it("holds a paused turn until it's resumed or taken over", () => {
    const paused = applyEvents(
      initialAgentsState,
      stream(spawned, [{ type: "turnPaused", turn: 3, reason: "loopGone", loop: ANA }]),
    );
    expect(paused.agents.t1.paused).toMatchObject({ turn: 3, reason: "loopGone", loop: ANA });
    expect(paused.agents.t1.transcript.at(-1)).toMatchObject({ kind: "turnPaused", loop: ANA });

    const resumed = applyEvents(paused, [{ seq: 3, agentId: "t1", at: 3, event: { type: "turnResumed", turn: 3, loop: ANA } }]);
    expect(resumed.agents.t1.paused).toBeNull();
    const taken = applyEvents(paused, [{ seq: 3, agentId: "t1", at: 3, event: { type: "turnTakenOver", turn: 3, from: ANA, to: SAM } }]);
    expect(taken.agents.t1.paused).toBeNull();
  });

  it("knows a turn waiting for its person until it starts", () => {
    const waiting = applyEvents(initialAgentsState, stream(spawned, [{ type: "turnWaiting", turn: 2, for: ANA }]));
    expect(waiting.agents.t1.waitingFor).toEqual({ turn: 2, member: ANA });
    const started = applyEvents(waiting, [{ seq: 3, agentId: "t1", at: 3, event: { type: "userMessage", turn: 2, text: "go" }, by: ANA }]);
    expect(started.agents.t1.waitingFor).toBeNull();
  });

  it("shows budget waits and missed scheduled runs in the transcript", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(spawned, [{ type: "waitingForBudget", member: ANA }], [{ type: "scheduleRunMissed", due: 900 }]),
    );
    expect(state.agents.t1.transcript.map((i) => i.kind)).toEqual(["waitingForBudget", "scheduleRunMissed"]);
  });

  it("folds project items from the snapshot and live", () => {
    const policy = {
      turns: "members",
      awayRuns: "wait",
      floor: "autoEdit",
      selfApprove: false,
      inviteMaxRole: "approver",
      budgets: { members: {} },
      keepCopies: false,
      allowGitFetch: "collaborator",
      shell: "owner",
      discoverable: false,
    } as const;
    const snapshot = applySnapshot(initialAgentsState, {
      events: [],
      lastSeq: 0,
      projectEvents: [{ seq: 1, projectId: "p_shop", at: 0, event: { type: "shared", name: "shop-app", policy } }],
    });
    const joined = applyProjectItem(snapshot, {
      seq: 2,
      projectId: "p_shop",
      at: 1,
      event: { type: "memberJoined", member: { id: ANA, label: "Ana", name: "Ana Lopes", color: 3, role: "collaborator" } },
    });
    expect(joined.shared.p_shop.members[ANA].label).toBe("Ana");
  });
});
