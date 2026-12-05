import { create } from "zustand";
import type { Envelope, Snapshot } from "@/lib/protocol";
import { applyEvent, applySnapshot, initialAgentsState, type AgentsState } from "./agents";

interface AgentsStore extends AgentsState {
  apply: (env: Envelope) => void;
  applySnapshot: (snapshot: Snapshot) => void;
}

export const useAgents = create<AgentsStore>((set) => ({
  ...initialAgentsState,
  apply: (env) => set((s) => applyEvent(s, env)),
  applySnapshot: (snapshot) => set((s) => applySnapshot(s, snapshot)),
}));
