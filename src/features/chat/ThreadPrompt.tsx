import { useDone } from "@/features/agents/done-store";
import { MergeBar } from "@/features/merging/MergeBar";
import { shownBar } from "@/features/merging/merge-state";
import { useMergePrompt } from "@/features/merging/use-merge";
import { finishedTurn, type AgentState } from "@/store/agents";
import { DonePrompt } from "./DonePrompt";

/**
 * The one slim bar above a finished thread's composer: unmerged work first, then "Done with this
 * thread?", then the project branch's new commits.
 */
export function ThreadPrompt({ agent }: { agent: AgentState }) {
  const prompt = useMergePrompt(agent);
  const turn = finishedTurn(agent);
  const doneAnswered = useDone((s) => turn !== null && s.notYet[agent.info.id] === turn);
  const bar = shownBar(prompt, turn !== null && !doneAnswered);
  if (bar === "done") return <DonePrompt agent={agent} />;
  return bar && prompt ? <MergeBar agent={agent} prompt={prompt} /> : null;
}
