import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "@/store/agents";
import { markSeen, seenAt, unannounced } from "./missed-reminders";

const HOUR = 3_600_000;
const NOW = 100 * HOUR;

function info(id: string): AgentInfo {
  return {
    id,
    parentId: null,
    rootId: id,
    projectId: "p1",
    kind: "thread",
    title: id,
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

function history(fired: [string, string, number][]) {
  let seq = 0;
  const env = (agentId: string, at: number, event: AgentEvent): Envelope => ({ seq: ++seq, agentId, at, event });
  const threads = [...new Set(fired.map(([thread]) => thread))];
  return applyEvents(initialAgentsState, [
    ...threads.map((id) => env(id, 0, { type: "spawned", agent: info(id) })),
    ...fired.map(([thread, message, at]) => env(thread, at, { type: "reminderFired", reminderId: `r-${message}`, message, reason: "It's 18:10" })),
  ]);
}

describe("reminders missed while no window listened", () => {
  const state = history([
    ["t1", "Old", NOW - 30 * HOUR],
    ["t1", "Seen", NOW - 2 * HOUR],
    ["t2", "On launch", NOW - 1000],
  ]);

  it("say whose turn set them, in a shared project", () => {
    const shared = applyEvents(initialAgentsState, [
      { seq: 1, agentId: "t1", at: 0, event: { type: "spawned", agent: info("t1") } },
      {
        seq: 2,
        agentId: "t1",
        at: 1,
        event: { type: "reminderSet", reminder: { id: "r1", message: "Ana's", trigger: [], state: "waiting", setBy: "m_ana" } },
      },
      { seq: 3, agentId: "t1", at: NOW - 1000, event: { type: "reminderFired", reminderId: "r1", message: "Ana's", reason: "It's 18:10" } },
    ]);
    expect(unannounced(shared, 0, NOW)).toEqual([{ threadId: "t1", projectId: "p1", message: "Ana's", at: NOW - 1000, setBy: "m_ana" }]);
  });

  it("are those after the last one announced, within a day", () => {
    expect(unannounced(state, NOW - 2 * HOUR, NOW)).toEqual([{ threadId: "t2", projectId: "p1", message: "On launch", at: NOW - 1000 }]);
    expect(unannounced(state, 0, NOW).map((r) => r.message)).toEqual(["Seen", "On launch"]);
  });

  describe("the last one announced", () => {
    beforeEach(() => {
      const items = new Map<string, string>();
      vi.stubGlobal("localStorage", { getItem: (k: string) => items.get(k) ?? null, setItem: (k: string, v: string) => items.set(k, v) });
    });

    it("only moves forward", () => {
      expect(seenAt()).toBe(0);
      markSeen(50);
      markSeen(20);
      expect(seenAt()).toBe(50);
    });
  });
});
