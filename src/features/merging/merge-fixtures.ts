// Threads with merge states for the merging tests, built through the real reducer.
import type { AgentEvent, AgentInfo, Envelope, MergeState } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentState } from "@/store/agents";

function info(id: string, projectId: string): AgentInfo {
  return {
    id,
    parentId: null,
    rootId: id,
    projectId,
    kind: "thread",
    title: `Thread ${id}`,
    color: 0,
    options: { model: "claude-opus-5-5", effort: "high", mode: "fullAuto" },
    cwd: "/tmp",
    branch: `muon/${id}`,
    forkedFrom: null,
    createdAt: 0,
  };
}

export function state(over: Partial<MergeState> = {}): MergeState {
  return { target: "main", head: "abc", ahead: 3, behind: 0, uncommitted: false, conflicts: 0, ...over };
}

interface ThreadOptions {
  id?: string;
  projectId?: string;
  /** When its turn ended. */
  stoppedAt?: number;
}

/** A thread that worked, went idle and then had its branch compared; `then` happens after that. */
export function thread(merge: MergeState | null, then: AgentEvent[] = [], { id = "t1", projectId = "p1", stoppedAt = 2000 }: ThreadOptions = {}): AgentState {
  const events: [number, AgentEvent][] = [
    [0, { type: "spawned", agent: info(id, projectId) }],
    [1000, { type: "status", status: "working", activity: null }],
    [stoppedAt, { type: "status", status: "idle", activity: null }],
    [stoppedAt, { type: "mergeChecked", state: merge }],
    ...then.map((event): [number, AgentEvent] => [stoppedAt, event]),
  ];
  const envelopes: Envelope[] = events.map(([at, event], i) => ({ seq: i + 1, agentId: id, at, event }));
  return applyEvents(initialAgentsState, envelopes).agents[id];
}
