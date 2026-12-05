import { describe, expect, it } from "vitest";
import type { AgentState } from "@/store/agents";
import { latestContextAgent } from "./context-row-store";

const agent = (id: string, kind: string, projectId: string, createdAt: number) =>
  ({ info: { id, kind, projectId, createdAt } }) as unknown as AgentState;

describe("latestContextAgent", () => {
  it("picks the newest context agent of the project", () => {
    const agents = {
      a: agent("a", "context", "p", 1),
      b: agent("b", "context", "p", 3),
      c: agent("c", "thread", "p", 5),
      d: agent("d", "context", "q", 9),
    };
    expect(latestContextAgent(agents, "p")?.info.id).toBe("b");
    expect(latestContextAgent(agents, "x")).toBeUndefined();
  });
});
