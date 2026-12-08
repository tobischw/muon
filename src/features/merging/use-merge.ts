// Who may merge where, what the user chose for finished threads, and the prompt a thread shows.
import { useSetting, settingValue } from "@/features/preferences/store";
import { roleIn } from "@/features/multiplayer/people";
import { useRole } from "@/features/multiplayer/use-people";
import { useRunners } from "@/features/runners/store";
import type { ProjectId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { canMergeAs, mergePrompt, promptKey, readWhenFinished, WHEN_FINISHED_KEY, type MergePrompt, type WhenFinished } from "./merge-state";
import { useMergeStore } from "./merge-store";

export function useCanMerge(projectId: ProjectId): boolean {
  return canMergeAs(useRole(projectId));
}

/** The same, read once outside React. */
export function canMergeIn(projectId: ProjectId): boolean {
  return canMergeAs(roleIn(projectId, useRunners.getState().list, useAgents.getState().shared[projectId]));
}

export function useWhenFinished(): WhenFinished {
  return readWhenFinished(useSetting<string>(WHEN_FINISHED_KEY, "ask"));
}

export function whenFinishedNow(): WhenFinished {
  return readWhenFinished(settingValue<string>(WHEN_FINISHED_KEY, "ask"));
}

/** The thread's merge prompt, unless the user said "Not yet" to this very situation. A merge being prepared always shows. */
export function useMergePrompt(agent: AgentState): MergePrompt | null {
  const role = useRole(agent.info.projectId);
  const whenFinished = useWhenFinished();
  const notYet = useMergeStore((s) => s.notYet[agent.info.id]);
  const prompt = mergePrompt(agent, role, whenFinished);
  const answered = prompt?.kind !== "preparing" && agent.merge && notYet === promptKey(agent.merge);
  return answered ? null : prompt;
}
