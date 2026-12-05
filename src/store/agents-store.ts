import { create } from "zustand";
import type { Envelope, Snapshot } from "@/lib/protocol";
import { applySnapshot, initialAgentsState, type AgentsState } from "./agents";
import { foldLive, type AppliedEvent } from "./live-batch";

interface AgentsStore extends AgentsState {
  /** Applies live events in one update; returns those applied, each with the state just before it. */
  applyLive: (envs: readonly Envelope[]) => AppliedEvent[];
  applySnapshot: (snapshot: Snapshot) => void;
}

export const useAgents = create<AgentsStore>((set, get) => ({
  ...initialAgentsState,
  applyLive: (envs) => {
    const { state, applied } = foldLive(get(), envs);
    if (applied.length > 0) set(state);
    return applied;
  },
  applySnapshot: (snapshot) => set((s) => applySnapshot(s, snapshot)),
}));
