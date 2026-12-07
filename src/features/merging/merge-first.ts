// "Merge first?" before a thread with unmerged commits moves to Done, asked once per state of its branch.
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { asksMergeFirst } from "./merge-state";
import { remember, useMergeStore } from "./merge-store";
import { canMergeIn, whenFinishedNow } from "./use-merge";

/** Whether moving `agentId` to Done should ask first. */
export function shouldAskMergeFirst(agentId: AgentId): boolean {
  const agent = useAgents.getState().agents[agentId];
  if (!agent) return false;
  const asked = useMergeStore.getState().askedBeforeDone[agentId];
  return asksMergeFirst(agent, canMergeIn(agent.info.projectId), whenFinishedNow(), asked);
}

export function askMergeFirst(agentId: AgentId): void {
  useMergeStore.setState({ mergeFirst: agentId });
}

/** The user answered, either way: not asked again until the branch has new commits. */
export function answerMergeFirst(agentId: AgentId, head: string): void {
  remember("askedBeforeDone", agentId, head);
  useMergeStore.setState({ mergeFirst: null });
}

export function dismissMergeFirst(): void {
  useMergeStore.setState({ mergeFirst: null });
}
