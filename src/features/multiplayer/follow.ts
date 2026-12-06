// Following someone, the way a design tool follows a collaborator: your transcript goes where
// theirs is until you scroll yourself or press Esc (docs/multiplayer/ux.md §6). Pure.
import type { AgentId, MemberId, RunnerId } from "@/lib/protocol";

export interface FollowTarget {
  runner: RunnerId;
  member: MemberId;
  label: string;
}

/** Where they are: a row of a transcript, by time. */
export interface FollowPlace {
  agentId: AgentId;
  itemAt: number;
}

export type Following = { target: FollowTarget; place: FollowPlace | null } | null;

export type FollowEvent =
  | { type: "follow"; target: FollowTarget }
  /** What their presence says now: their place, if they're in a transcript, and whether they're still here. */
  | { type: "heard"; place: FollowPlace | null; here: boolean }
  /** You scrolled, or pressed Esc. */
  | { type: "stop" };

export interface FollowStep {
  following: Following;
  /** Where to take your view, when they moved. */
  go: FollowPlace | null;
}

const samePlace = (a: FollowPlace | null, b: FollowPlace | null) => a?.agentId === b?.agentId && a?.itemAt === b?.itemAt;

export function followStep(following: Following, event: FollowEvent): FollowStep {
  switch (event.type) {
    case "follow":
      return { following: { target: event.target, place: null }, go: null };
    case "stop":
      return { following: null, go: null };
    case "heard": {
      if (!following) return { following, go: null };
      if (!event.here) return { following: null, go: null };
      // Idle, or looking at something other than a transcript: stay where they last were.
      if (!event.place || samePlace(event.place, following.place)) return { following, go: null };
      return { following: { ...following, place: event.place }, go: event.place };
    }
  }
}

/** "Following Ana · Esc to stop". */
export function followLine(label: string): string {
  return `Following ${label} · Esc to stop`;
}
