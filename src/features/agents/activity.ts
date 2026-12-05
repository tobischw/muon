import type { AgentState } from "@/store/agents";
import { firstQuestion } from "@/features/chat/items/questions";
import { STATUS_LABEL } from "./status";

/** One line saying what the agent is doing now, or how it ended. */
export function activityLine(agent: AgentState): string {
  switch (agent.status) {
    case "thinking":
    case "working":
      return agent.activity ?? STATUS_LABEL[agent.status];
    case "waiting":
      // The question itself says enough; a permission reads as the action awaiting approval.
      if (agent.pendingPermission) return `Approve: ${agent.pendingPermission.title}`;
      if (agent.pendingQuestion) return firstQuestion(agent.pendingQuestion);
      return agent.activity?.replace(/^Asks: /, "") ?? "Waiting on you";
    case "failed":
      return agent.outcome?.kind === "failed" ? agent.outcome.error : "Failed";
    case "done":
      return agent.outcome?.kind === "done" && agent.outcome.summary ? agent.outcome.summary : "Done";
    default:
      return STATUS_LABEL[agent.status];
  }
}
