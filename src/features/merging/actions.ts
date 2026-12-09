// Merging a thread and bringing the project's new commits into threads. Both ask the thread's agent:
// Merge has it commit, bring the project's branch in, resolve conflicts, run the checks and merge its
// branch into the checkout; Muon records the merge when that turn ends. Failures to ask are toasts.
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { requestEndedAfter } from "./merge-state";

const targetOf = (agentId: AgentId) => useAgents.getState().agents[agentId]?.merge?.target ?? "your branch";

/**
 * Merge: the agent merges the branch. A remote runner's thread merges at once. `quiet` leaves the
 * saying to the bar, which shows "Merging into main…". Whether it started.
 */
export async function mergeThread(agentId: AgentId, { quiet = false } = {}): Promise<boolean> {
  const target = targetOf(agentId);
  try {
    const outcome = await api.mergeThread(agentId);
    if (outcome.kind === "done") toast.success(`Merged into ${target}`);
    else if (!quiet) toast(`Merging into ${target}`);
    return true;
  } catch (err) {
    toast.error("Couldn't merge", { description: String(err) });
    return false;
  }
}

/** Merge, then wait for how it ends: true once merged, false when it wasn't. */
export async function mergeAndWait(agentId: AgentId): Promise<boolean> {
  const before = useAgents.getState().agents[agentId]?.mergeRequest?.seq ?? 0;
  const target = targetOf(agentId);
  try {
    const outcome = await api.mergeThread(agentId);
    if (outcome.kind === "done") {
      toast.success(`Merged into ${target}`);
      return true;
    }
  } catch (err) {
    toast.error("Couldn't merge", { description: String(err) });
    return false;
  }
  return new Promise((resolve) => {
    const ended = () => requestEndedAfter(useAgents.getState().agents[agentId], before);
    const now = ended();
    if (now !== null) return resolve(now);
    const unsubscribe = useAgents.subscribe(() => {
      const merged = ended();
      if (merged === null) return;
      unsubscribe();
      resolve(merged);
    });
  });
}

/** Cancel on "Merging into main…": a waiting request is withdrawn, a running one stopped. */
export async function cancelMerge(agentId: AgentId): Promise<void> {
  try {
    await api.cancelMerge(agentId);
  } catch (err) {
    toast.error("Couldn't cancel the merge", { description: String(err) });
  }
}

/** Update: the agent brings the project branch's new commits in; the transcript shows it working. */
export async function updateThread(agentId: AgentId): Promise<boolean> {
  try {
    await api.updateThread(agentId);
    return true;
  } catch (err) {
    toast.error("Couldn't update", { description: String(err) });
    return false;
  }
}

/** "Update all threads": asks each thread's agent, then a line about how that went. */
export async function updateAll(agentIds: readonly AgentId[]): Promise<void> {
  const results = await Promise.allSettled(agentIds.map((id) => api.updateThread(id)));
  const asked = results.filter((r) => r.status === "fulfilled" && r.value.kind === "asked").length;
  const failed = results.flatMap((r) => (r.status === "rejected" ? [r.reason] : []));
  if (asked > 0) toast(asked === 1 ? "Updating 1 thread" : `Updating ${asked} threads`);
  if (failed.length > 0) {
    const threads = failed.length === 1 ? "1 thread" : `${failed.length} threads`;
    toast.error(`Couldn't update ${threads}`, { description: String(failed[0]) });
  }
}
