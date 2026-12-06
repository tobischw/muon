import { create } from "zustand";
import type { Envelope, ProjectEnvelope, Snapshot } from "@/lib/protocol";
import { applyProjectItem, applySnapshot, initialAgentsState, type AgentsState } from "./agents";
import { foldLive, type AppliedEvent } from "./live-batch";

interface AgentsStore extends AgentsState {
  /** Applies live events in one update; returns those applied, each with the state just before it. */
  applyLive: (envs: readonly Envelope[]) => AppliedEvent[];
  applySnapshot: (snapshot: Snapshot) => void;
  /** A shared host's project item (`projectEvent`), live. */
  applyProjectItem: (envelope: ProjectEnvelope) => void;
}

export const useAgents = create<AgentsStore>((set, get) => ({
  ...initialAgentsState,
  applyLive: (envs) => {
    const { state, applied } = foldLive(get(), envs);
    if (applied.length > 0) set(state);
    return applied;
  },
  applySnapshot: (snapshot) => set((s) => applySnapshot(s, snapshot)),
  applyProjectItem: (envelope) => set((s) => applyProjectItem(s, envelope)),
}));
