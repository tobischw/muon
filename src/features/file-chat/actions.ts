// Starting a conversation about one file, and discarding a file's changes.
import { toast } from "sonner";
import { create } from "zustand";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useFocus } from "@/store/focus";
import { newThreadKey } from "@/features/chat/attachments/store";
import { mountedDock } from "@/features/workspace/dock-registry";
import { openAgent, openNewThread, openPanel } from "@/features/workspace/open";
import { isPanelParams } from "@/features/workspace/panels";
import { useFocusDrafts } from "./store";

/**
 * Opens a composer with the file as the subject of its next message: a new thread's (on its own
 * branch), or the file's own thread's. You then say what you want done with it.
 */
export function chatAboutFile(agentId: AgentId, path: string, where: "newThread" | "thread"): void {
  const agent = useAgents.getState().agents[agentId];
  if (!agent) return;
  if (where === "newThread") {
    useFocusDrafts.getState().set(newThreadKey(agent.info.projectId), path);
    openNewThread();
    return;
  }
  const threadId = agent.info.rootId;
  useFocusDrafts.getState().set(threadId, path);
  openAgent(threadId, { keep: true });
  useFocus.getState().focusInput("composer");
}

/** The file whose tab is in front in the active dock, if a file's is. */
export function frontFile(): { agentId: AgentId; path: string } | null {
  const params = mountedDock()?.api.activePanel?.params;
  return isPanelParams(params) && params.kind === "file" ? { agentId: params.agentId, path: params.path } : null;
}

/** The file's tab on its changes, live as agents edit. */
export function openFileChanges(threadId: AgentId, path: string, options: { beside?: boolean } = {}): void {
  openPanel({ kind: "file", agentId: threadId, path, view: "changes" }, options);
}

/** Beside a thread a conversation about the file just started in. */
export function showFileChanges(threadId: AgentId, path: string): void {
  openFileChanges(threadId, path, { beside: true });
}

interface DiscardRequest {
  agentId: AgentId;
  path: string;
}

export const useDiscardRequest = create<{ request: DiscardRequest | null }>(() => ({ request: null }));

/** Asks before discarding: the agent's work on the file is lost. */
export function requestDiscardFile(agentId: AgentId, path: string): void {
  useDiscardRequest.setState({ request: { agentId, path } });
}

export function dismissDiscardFile(): void {
  useDiscardRequest.setState({ request: null });
}

/** Restores the file to where its thread started; resolves to whether it did. */
export async function discardFile(agentId: AgentId, path: string): Promise<boolean> {
  try {
    await api.discardFileChanges(agentId, path);
    return true;
  } catch (err) {
    toast.error("Couldn't discard the changes", { description: String(err) });
    return false;
  }
}
