// Merging a thread (committing first when asked), bringing the project's new commits into threads,
// and asking an agent to resolve conflicts. Each resolves to whether it worked; failures are toasts.
// Conflicts Merge or Update run into usually go to the agent on their own; a toast says which.
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentId, MergeOutcome } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { conflictedThreadsLine, conflictsNotice } from "./merge-state";

const targetOf = (agentId: AgentId) => useAgents.getState().agents[agentId]?.merge?.target ?? "your branch";

/** Merged (or brought in); otherwise says what the conflicts came to. */
function didIt(agentId: AgentId, outcome: MergeOutcome): boolean {
  if (outcome.kind === "done") return true;
  const { title, description } = conflictsNotice(outcome);
  const ask = { label: "Ask the agent to fix", onClick: () => void askAgentToFix(agentId) };
  toast(title, outcome.asked ? { description } : { action: ask });
  return false;
}

export async function mergeThread(agentId: AgentId): Promise<boolean> {
  const target = targetOf(agentId);
  try {
    const merged = didIt(agentId, await api.mergeThread(agentId));
    if (merged) toast.success(`Merged into ${target}`);
    return merged;
  } catch (err) {
    toast.error("Couldn't merge", { description: String(err) });
    return false;
  }
}

/** "Commit and merge": commits what's uncommitted with the thread's title as the message, then merges. */
export async function commitAndMerge(agentId: AgentId): Promise<boolean> {
  const title = useAgents.getState().agents[agentId]?.info.title ?? "Thread work";
  try {
    await api.commitThread(agentId, title);
  } catch (err) {
    toast.error("Couldn't commit", { description: String(err) });
    return false;
  }
  return mergeThread(agentId);
}

/** Brings the project branch's new commits into the thread; the transcript says what came in. */
export async function updateThread(agentId: AgentId): Promise<boolean> {
  try {
    return didIt(agentId, await api.updateThread(agentId));
  } catch (err) {
    toast.error("Couldn't update", { description: String(err) });
    return false;
  }
}

/** "Update all threads": each in turn, then a line about how it went. */
export async function updateAll(agentIds: readonly AgentId[]): Promise<void> {
  const results = await Promise.allSettled(agentIds.map((id) => api.updateThread(id)));
  const outcomes = results.flatMap((r) => (r.status === "fulfilled" ? [r.value] : []));
  const failed = results.flatMap((r) => (r.status === "rejected" ? [r.reason] : []));
  const updated = outcomes.filter((o) => o.kind === "done").length;
  const conflicted = outcomes.flatMap((o) => (o.kind === "conflicts" ? [o] : []));
  if (updated > 0) toast.success(updated === 1 ? "Updated 1 thread" : `Updated ${updated} threads`);
  if (conflicted.length > 0) {
    const asked = conflicted.every((o) => o.asked);
    const title = conflictedThreadsLine(conflicted.length, conflicted[0].target);
    toast(title, asked ? { description: "Their agents were asked to resolve them." } : {});
  }
  if (failed.length > 0) {
    const threads = failed.length === 1 ? "1 thread" : `${failed.length} threads`;
    toast.error(`Couldn't update ${threads}`, { description: String(failed[0]) });
  }
}

/** "Ask the agent to fix": it resolves the conflicts in its own worktree; Merge comes back once it's done. */
export async function askAgentToFix(agentId: AgentId): Promise<void> {
  try {
    await api.resolveConflicts(agentId);
  } catch (err) {
    toast.error("Couldn't ask the agent", { description: String(err) });
  }
}
