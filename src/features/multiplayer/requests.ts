// What shared hosts ask of this person, folded from engine events: people waiting to be let in
// (docs/multiplayer/ux.md §5) and turns offered to run on this person's account (§9). Pure.
import type { AgentId, DeviceId, EngineEvent, MemberId, ProjectId, Role, RunnerId, TurnOfferReason } from "@/lib/protocol";

export interface WaitingPerson {
  runner: RunnerId;
  projectId: ProjectId;
  device: DeviceId;
  label: string;
  role: Role;
  /** `482 913`: let them in only if they read the same code. */
  code: string;
  expires: number;
  /** Another device of yours, which you expect. */
  yours?: boolean;
  /** The member it's another device of, when it's one: someone known, with their picture. */
  member?: MemberId;
  /** When this desktop heard they asked. */
  since: number;
}

export interface TurnOfferRequest {
  runner: RunnerId;
  agentId: AgentId;
  turn: number;
  reason: TurnOfferReason;
}

export interface Requests {
  waiting: WaitingPerson[];
  offers: TurnOfferRequest[];
}

export const NO_REQUESTS: Requests = { waiting: [], offers: [] };

export type RequestsAction =
  /** `at`: when it arrived. */
  | { type: "event"; event: EngineEvent; at: number }
  /** Let in or denied: their row goes. */
  | { type: "settled"; device: DeviceId }
  /** Claimed or dismissed. */
  | { type: "offerDone"; agentId: AgentId; turn: number };

export function reduceRequests(state: Requests, action: RequestsAction): Requests {
  switch (action.type) {
    case "event": {
      const { event } = action;
      if (event.type === "waiting") {
        const { type: _type, ...person } = event;
        return { ...state, waiting: [...state.waiting.filter((w) => w.device !== person.device), { ...person, since: action.at }] };
      }
      // Let in or denied on another device, or by another admin.
      if (event.type === "waitingEnded") return { ...state, waiting: state.waiting.filter((w) => w.device !== event.device) };
      if (event.type === "turnOffer") {
        const { type: _type, ...offer } = event;
        const others = state.offers.filter((o) => !sameTurn(o, offer));
        return { ...state, offers: [...others, offer] };
      }
      return state;
    }
    case "settled":
      return { ...state, waiting: state.waiting.filter((w) => w.device !== action.device) };
    case "offerDone":
      return { ...state, offers: state.offers.filter((o) => !sameTurn(o, action)) };
  }
}

function sameTurn(a: { agentId: AgentId; turn: number }, b: { agentId: AgentId; turn: number }): boolean {
  return a.agentId === b.agentId && a.turn === b.turn;
}

/** Waiting room entries that haven't lapsed (15 minutes, protocol §2.5). */
export function currentWaiting(state: Requests, now: number): WaitingPerson[] {
  return state.waiting.filter((w) => w.expires > now);
}
