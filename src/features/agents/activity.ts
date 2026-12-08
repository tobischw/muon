import { isActive, type AgentState, type TranscriptItem } from "@/store/agents";
import { firstQuestion } from "@/features/chat/items/questions";
import { callTitle } from "@/features/chat/items/tool-title";
import { STATUS_LABEL } from "./status";

/** One line saying what the agent is doing now, or how it ended. */
export function activityLine(agent: AgentState): string {
  switch (agent.status) {
    case "thinking":
      return agent.activity ?? STATUS_LABEL[agent.status];
    case "working":
      return workingLine(agent) ?? STATUS_LABEL[agent.status];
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

/** How far back the calls running now can be: they started together, at the transcript's end. */
const RUNNING_CALLS_WITHIN = 40;

/**
 * The engine names a running call by its title ("Run git status --short; …", "+2 more"); a command
 * without a description reads as its row does instead ("Check git status +2 more").
 */
function workingLine(agent: AgentState): string | null {
  const { activity, transcript } = agent;
  if (!activity) return null;
  let first: Extract<TranscriptItem, { kind: "tool" }> | null = null;
  for (let i = transcript.length - 1; i >= Math.max(0, transcript.length - RUNNING_CALLS_WITHIN); i--) {
    const item = transcript[i];
    if (item.kind === "tool" && item.result === null) first = item;
  }
  if (!first || !activity.startsWith(first.call.title)) return activity;
  return callTitle(first.call) + activity.slice(first.call.title.length);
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
