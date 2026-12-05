// Deleting a thread asks for confirmation first; this holds which thread is being asked about.
import { create } from "zustand";
import type { AgentId } from "@/lib/protocol";

export const useDeleteRequest = create<{ agentId: AgentId | null }>(() => ({ agentId: null }));

export function requestDelete(agentId: AgentId): void {
  useDeleteRequest.setState({ agentId });
}

export function dismissDelete(): void {
  useDeleteRequest.setState({ agentId: null });
}
