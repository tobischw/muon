// Follows shared hosts' engine news: project items go to the agents store, waiting people and
// turn offers to the requests list, presence to its store (docs/multiplayer/ux.md §5, §6, §9).
import type { UnlistenFn } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api, onEngineEvent } from "@/lib/api";
import type { AgentId, DeviceId, ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { openView } from "@/features/workspace/open";
import { useTabs } from "@/features/workspace/tabs-store";
import { followJoinLinks } from "./join-links";
import { applyPresence } from "./presence-store";
import { NO_REQUESTS, reduceRequests, type RequestsAction, type Requests, type TurnOfferRequest } from "./requests";

export const useRequests = create<Requests>(() => NO_REQUESTS);

/** The request the Multiplayer panel was opened on, which it brings into view once. */
export const useRevealedRequest = create<{ device: DeviceId | null }>(() => ({ device: null }));

function dispatch(action: RequestsAction): void {
  useRequests.setState((state) => reduceRequests(state, action));
}

/** Follows project items, waiting people, turn offers, presence and opened join links. Resolves to the unlisten function. */
export async function followMultiplayer(): Promise<UnlistenFn> {
  const unlistenLinks = await followJoinLinks();
  const unlistenEvents = await onEngineEvent((event) => {
    if (event.type === "projectEvent") {
      useAgents.getState().applyProjectItem(event.envelope);
      // Joined, left or unshared projects change the project list.
      if (["shared", "unshared", "memberLeft", "memberRemoved"].includes(event.envelope.event.type)) {
        void useWorkspace.getState().load();
      }
    } else if (event.type === "waiting" || event.type === "waitingEnded" || event.type === "turnOffer") {
      dispatch({ type: "event", event, at: Date.now() });
    } else if (event.type === "presence") {
      applyPresence(event.runner, event.entries);
    }
  });
  return () => {
    unlistenLinks();
    unlistenEvents();
  };
}

export async function admit(device: DeviceId): Promise<void> {
  await api.admit(device);
  dispatch({ type: "settled", device });
}

export async function deny(device: DeviceId): Promise<void> {
  await api.deny(device);
  dispatch({ type: "settled", device });
}

export async function claimOffer(offer: TurnOfferRequest): Promise<void> {
  await api.claimOffer(offer.agentId, offer.turn, offer.reason);
  dispatch({ type: "offerDone", agentId: offer.agentId, turn: offer.turn });
}

export function dismissOffer(agentId: AgentId, turn: number): void {
  dispatch({ type: "offerDone", agentId, turn });
}

/** Opens the Multiplayer panel on a request: in its project's tab when that project is open here. */
export function revealRequest(projectId: ProjectId, device: DeviceId): void {
  if (useWorkspace.getState().projects.some((p) => p.id === projectId)) useTabs.getState().openProject(projectId);
  useRevealedRequest.setState({ device });
  openView({ kind: "people" });
}
