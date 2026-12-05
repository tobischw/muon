import { createContext, useContext } from "react";
import type { AgentId } from "@/lib/protocol";

/** The agent whose transcript is being rendered; several can be open side by side. */
export const TranscriptAgentContext = createContext<AgentId | null>(null);

export function useTranscriptAgentId(): AgentId | null {
  return useContext(TranscriptAgentContext);
}
