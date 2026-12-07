// Merging a thread (committing first when asked), bringing the project's new commits into threads,
// and asking an agent to resolve conflicts. Each resolves to whether it worked; failures are toasts.
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { fixConflictsMessage } from "./merge-state";

const targetOf = (agentId: AgentId) => useAgents.getState().agents[agentId]?.merge?.target ?? "your branch";

export async function mergeThread(agentId: AgentId): Promise<boolean> {
  const target = targetOf(agentId);
  try {
    await api.mergeThread(agentId);
    toast.success(`Merged into ${target}`);
    return true;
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
    await api.updateThread(agentId);
    return true;
  } catch (err) {
    toast.error("Couldn't update", { description: String(err) });
    return false;
  }
}

/** "Update all threads": each in turn, then one line about how it went. */
export async function updateAll(agentIds: readonly AgentId[]): Promise<void> {
  const results = await Promise.allSettled(agentIds.map((id) => api.updateThread(id)));
  const failed = results.flatMap((r) => (r.status === "rejected" ? [r.reason] : []));
  const updated = results.length - failed.length;
  if (updated > 0) toast.success(updated === 1 ? "Updated 1 thread" : `Updated ${updated} threads`);
  if (failed.length > 0) {
    const threads = failed.length === 1 ? "1 thread" : `${failed.length} threads`;
    toast.error(`Couldn't update ${threads}`, { description: String(failed[0]) });
  }
}

/** Sends the agent the conflicts to resolve in its own worktree; Merge comes back once it's done. */
export async function askAgentToFix(agentId: AgentId): Promise<void> {
  const merge = useAgents.getState().agents[agentId]?.merge;
  if (!merge) return;
  try {
    await api.sendMessage(agentId, fixConflictsMessage(merge));
  } catch (err) {
    toast.error("Couldn't message the agent", { description: String(err) });
  }
}
