// User actions on agents that can fail; failures surface as toasts.
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentId, AttachmentUpload } from "@/lib/protocol";
import { askMergeFirst, shouldAskMergeFirst } from "@/features/merging/merge-first";
import { computerOf } from "@/features/multiplayer/people";
import { useRunners } from "@/features/runners/store";
import { openAgent } from "@/features/workspace/open";
import { useAgents } from "@/store/agents-store";
import { usePersonalPins } from "@/store/personal-pins-store";
import type { SendAction } from "./send-mode";

export async function forkAt(agentId: AgentId, turn: number): Promise<void> {
  try {
    const id = await api.forkThread(agentId, turn);
    openAgent(id, { keep: true });
  } catch (err) {
    toast.error("Couldn't fork", { description: String(err) });
  }
}

/** Runs a thread's failed last step again, without a new message. */
export async function retryTurn(agentId: AgentId): Promise<void> {
  try {
    await api.retryTurn(agentId);
  } catch (err) {
    toast.error("Couldn't retry", { description: String(err) });
  }
}

/** Continues a thread whose turn was cut off when Muon closed, without a new message. */
export async function resumeTurn(agentId: AgentId): Promise<void> {
  try {
    await api.resumeTurn(agentId);
  } catch (err) {
    toast.error("Couldn't resume", { description: String(err) });
  }
}

export async function stopAgent(agentId: AgentId): Promise<void> {
  try {
    await api.cancelAgent(agentId);
  } catch (err) {
    toast.error("Couldn't stop the agent", { description: String(err) });
  }
}

/**
 * Sends a message from an agent's composer. Stop & send stops the agent, then queues the
 * message so it starts right after. Throws instead of toasting, so the composer keeps the draft.
 */
export async function sendFromComposer(
  agentId: AgentId,
  text: string,
  action: SendAction,
  attachments: AttachmentUpload[],
  shareWith: string[] = [],
  focusFile: string | null = null,
): Promise<void> {
  if (action !== "stopAndSend") return api.sendMessage(agentId, text, action, attachments, shareWith, focusFile);
  await stopAgent(agentId);
  await api.sendMessage(agentId, text, "queue", attachments, shareWith, focusFile);
}

/** Withdraws a message the agent hasn't received yet; resolves to whether it was withdrawn. */
export async function cancelQueued(agentId: AgentId, messageId: string): Promise<boolean> {
  try {
    await api.cancelQueuedMessage(agentId, messageId);
    return true;
  } catch (err) {
    toast.error("Couldn't withdraw the message", { description: String(err) });
    return false;
  }
}

/**
 * Stops the agent's turn and runs this waiting message next. It fails when the message was
 * delivered or the agent stopped meanwhile; the transcript already shows that, so only a
 * message still waiting gets a toast.
 */
export async function interruptWith(agentId: AgentId, messageId: string): Promise<void> {
  try {
    await api.interruptWithMessage(agentId, messageId);
  } catch (err) {
    const waiting = useAgents.getState().agents[agentId]?.queued.some((m) => m.id === messageId);
    if (waiting) toast.error("Couldn't interrupt", { description: String(err) });
  }
}

/**
 * Moves a thread to Done or reopens it. The engine stops it first if it's running. A thread with
 * commits that aren't merged asks "Merge first?" instead, once for those commits.
 */
export async function archiveThread(agentId: AgentId, archived: boolean): Promise<void> {
  if (archived && shouldAskMergeFirst(agentId)) return askMergeFirst(agentId);
  await setThreadArchived(agentId, archived);
}

/** Moves a thread to Done or back without asking anything first. */
export async function setThreadArchived(agentId: AgentId, archived: boolean): Promise<void> {
  try {
    await api.archiveThread(agentId, archived);
  } catch (err) {
    toast.error(archived ? "Couldn't move the thread to Done" : "Couldn't reopen the thread", { description: String(err) });
  }
}

/**
 * Pins a thread to the top of the tree (never auto-archived) or unpins it. A thread on someone
 * else's computer is pinned on this Mac only: pins are each person's own.
 */
export async function pinThread(agentId: AgentId, pinned: boolean): Promise<void> {
  const projectId = useAgents.getState().agents[agentId]?.info.projectId;
  const computer = projectId ? computerOf(projectId, useRunners.getState().list) : null;
  if (computer && !computer.mine) {
    usePersonalPins.getState().setPinned(agentId, pinned);
    return;
  }
  try {
    await api.pinThread(agentId, pinned);
  } catch (err) {
    toast.error(pinned ? "Couldn't pin the thread" : "Couldn't unpin the thread", { description: String(err) });
  }
}
