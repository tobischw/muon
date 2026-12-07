import { create } from "zustand";
import type { Envelope, ProjectEnvelope, Snapshot } from "@/lib/protocol";
import { applyProjectItem, applySnapshot, initialAgentsState, type AgentsState } from "./agents";
import { foldLive, type AppliedEvent } from "./live-batch";
import { layerPins, unpinnedBetween } from "./personal-pins";
import { usePersonalPins } from "./personal-pins-store";

interface AgentsStore extends AgentsState {
  /** Applies live events in one update; returns those applied, each with the state just before it. */
  applyLive: (envs: readonly Envelope[]) => AppliedEvent[];
  applySnapshot: (snapshot: Snapshot) => void;
  /** A shared host's project item (`projectEvent`), live. */
  applyProjectItem: (envelope: ProjectEnvelope) => void;
}

/** `state` with the pins this Mac keeps for threads on other computers laid over it. */
function withPinsHere(state: AgentsState): AgentsState {
  return { ...state, agents: layerPins(state.agents, usePersonalPins.getState().pins) };
}

export const useAgents = create<AgentsStore>((set, get) => ({
  ...initialAgentsState,
  applyLive: (envs) => {
    const { state, applied } = foldLive(get(), envs);
    if (applied.length > 0) set(withPinsHere(state));
    return applied;
  },
  applySnapshot: (snapshot) => set((s) => withPinsHere(applySnapshot(s, snapshot))),
  applyProjectItem: (envelope) => set((s) => applyProjectItem(s, envelope)),
}));

// Pinning or unpinning a thread here shows at once.
usePersonalPins.subscribe(({ pins }, before) => {
  if (pins === before.pins) return;
  useAgents.setState((s) => ({ agents: layerPins(s.agents, pins, unpinnedBetween(before.pins, pins)) }));
});
