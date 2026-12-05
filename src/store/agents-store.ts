import { create } from "zustand";
import type { Envelope } from "@/lib/protocol";
import { applyEvent, applyEvents, initialAgentsState, type AgentsState } from "./agents";

interface AgentsStore extends AgentsState {
  apply: (env: Envelope) => void;
  applyAll: (envs: readonly Envelope[]) => void;
}

export const useAgents = create<AgentsStore>((set) => ({
  ...initialAgentsState,
  apply: (env) => set((s) => applyEvent(s, env)),
  applyAll: (envs) => set((s) => applyEvents(s, envs)),
}));
