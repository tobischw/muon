import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, Task } from "@/lib/protocol";
import { applyEvents, initialAgentsState } from "./agents";

const thread: AgentInfo = {
  id: "t1",
  parentId: null,
  rootId: "t1",
  projectId: "p1",
  kind: "thread",
  title: "t1",
  color: 0,
  options: { model: "m", effort: "high", mode: "autoEdit" },
  cwd: "/tmp",
  branch: null,
  forkedFrom: null,
  createdAt: 0,
};

function stream(...events: AgentEvent[]): Envelope[] {
  return events.map((event, i) => ({ seq: i + 1, agentId: "t1", at: i, event }));
}

function task(id: number, title: string, status: Task["status"] = "pending"): Task {
  return { id, title, detail: null, status, note: null };
}

function tasksCall(id: string): AgentEvent {
  return { type: "toolStarted", call: { id, name: "tasks", title: "Tasks", detail: null, childAgentId: null } };
}

describe("tasksChanged", () => {
  it("keeps each agent's latest list and where each task last changed", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        { type: "spawned", agent: thread },
        tasksCall("c1"), // seq 2
        { type: "tasksChanged", tasks: [task(1, "Read", "in_progress"), task(2, "Write")], by: "agent" },
        tasksCall("c2"), // seq 4
        { type: "tasksChanged", tasks: [task(1, "Read", "done"), task(2, "Write")], by: "agent" },
      ),
    );
    const tasks = state.agents.t1.tasks;
    expect(tasks.map((t) => [t.id, t.status, t.changeKey])).toEqual([
      [1, "done", "4"],
      [2, "pending", "2"],
    ]);
  });

  it("starts empty and replaces the list as a whole", () => {
    const spawned = applyEvents(initialAgentsState, stream({ type: "spawned", agent: thread }));
    expect(spawned.agents.t1.tasks).toEqual([]);

    const cleared = applyEvents(
      spawned,
      stream(
        { type: "spawned", agent: thread },
        { type: "tasksChanged", tasks: [task(1, "Read")], by: "user" },
        { type: "tasksChanged", tasks: [], by: "user" },
      ),
    );
    expect(cleared.agents.t1.tasks).toEqual([]);
  });
});
