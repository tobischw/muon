import { isActive, type AgentState } from "@/store/agents";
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

/**
 * Whether a sidebar row shows its activity line. Not when the line would only name a settled status
 * ("Ready", "Done"): the glyph says that. A finished subagent's answer shows only while its thread
 * is the one open (`threadOpen`), so the tree stays quiet; live and failed ones always say why.
 */
export function showsActivity(agent: AgentState, threadOpen: boolean): boolean {
  if (isActive(agent.status)) return true;
  if (activityLine(agent) === STATUS_LABEL[agent.status]) return false;
  return agent.info.kind !== "subagent" || agent.status === "failed" || threadOpen;
}
