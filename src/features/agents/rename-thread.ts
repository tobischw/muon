// Renaming a thread by hand: which thread's name is being edited, and saving it. A thread the
// user renamed is never named automatically again.
import { toast } from "sonner";
import { create } from "zustand";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";

export const useRenameRequest = create<{ agentId: AgentId | null }>(() => ({ agentId: null }));

export function requestRename(agentId: AgentId): void {
  useRenameRequest.setState({ agentId });
}

export function endRename(): void {
  useRenameRequest.setState({ agentId: null });
}

/** The name to save from what was typed: one line, trimmed. Null when empty or unchanged. */
export function typedTitle(input: string, current: string): string | null {
  const title = input.split(/\s+/).filter(Boolean).join(" ");
  return title === "" || title === current ? null : title;
}

export async function renameThread(agentId: AgentId, input: string, current: string): Promise<void> {
  endRename();
  const title = typedTitle(input, current);
  if (title === null) return;
  try {
    await api.renameThread(agentId, title);
  } catch (err) {
    toast.error("Couldn't rename the thread", { description: String(err) });
  }
}
