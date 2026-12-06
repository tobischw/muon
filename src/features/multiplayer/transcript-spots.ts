// Where other people are in a transcript (docs/multiplayer/protocol.md §7, ux.md §6): the row a
// person's open transcript is scrolled to, from the `focus` of their presence. Kept after they go
// idle, so their mark fades instead of vanishing. Pure.
import type { AgentId, MemberId, MemberInfo, PresenceEntry, PresencePlace, RunnerId } from "@/lib/protocol";
import { isActive, type PersonHere } from "./presence";

/** One person's place in a transcript: the agent it's of and the time of the row they're at. */
export interface Spot {
  runner: RunnerId;
  member: MemberId;
  agentId: AgentId;
  itemAt: number;
}

/** Spots by `runner/member`. */
export type Spots = Readonly<Record<string, Spot>>;

export const NO_SPOTS: Spots = {};

const spotId = (runner: RunnerId, member: MemberId) => `${runner}/${member}`;

/** The transcript place in a presence focus, if it names one. */
export function transcriptPlace(focus: PresencePlace | undefined): { agentId: AgentId; itemAt: number } | null {
  if (focus?.kind !== "thread" || !focus.thread || focus.itemAt === undefined) return null;
  return { agentId: focus.thread, itemAt: focus.itemAt };
}

/**
 * Folds `runner`'s whole presence list into the spots: each person's newest transcript place
 * replaces their spot; looking at something else drops it; idle (no view) keeps it; gone from the
 * list drops it.
 */
export function foldSpots(spots: Spots, runner: RunnerId, entries: readonly PresenceEntry[]): Spots {
  const next: Record<string, Spot> = {};
  for (const [id, spot] of Object.entries(spots)) if (spot.runner !== runner) next[id] = spot;
  const byMember = new Map<MemberId, PresenceEntry[]>();
  for (const entry of entries) byMember.set(entry.member, [...(byMember.get(entry.member) ?? []), entry]);
  for (const [member, devices] of byMember) {
    const id = spotId(runner, member);
    const viewing = [...devices].sort((a, b) => b.at - a.at).find((e) => e.view);
    if (!viewing) {
      if (spots[id]) next[id] = spots[id];
      continue;
    }
    const place = transcriptPlace(viewing.focus);
    if (place) next[id] = { runner, member, ...place };
  }
  return next;
}

/** Someone's spot in `agentId`'s transcript, with whether they're idle now. */
export interface SpotHere {
  spot: Spot;
  person: PersonHere;
  idle: boolean;
}

/** The people in `agentId`'s transcript: active ones where they are, idle ones where they were. */
export function spotsIn(spots: Spots, people: readonly PersonHere[], agentId: AgentId, now: number): SpotHere[] {
  return people.flatMap((person) => {
    const spot = spots[spotId(person.runner, person.member)];
    return spot && spot.agentId === agentId ? [{ spot, person, idle: !isActive(person, now) }] : [];
  });
}

/** Someone else in a transcript, as its sideline marks them. */
export interface TranscriptPeer {
  member: MemberId;
  label: string;
  color: number;
  itemAt: number;
  idle: boolean;
}

/**
 * The project's other members in `agentId`'s transcript. `you` is your member id where it runs,
 * or null on your own Mac, where you're its owner.
 */
export function peersIn(
  spots: Spots,
  people: readonly PersonHere[],
  agentId: AgentId,
  now: number,
  members: Readonly<Record<MemberId, MemberInfo>>,
  you: MemberId | null,
): TranscriptPeer[] {
  return spotsIn(spots, people, agentId, now).flatMap(({ spot, idle }) => {
    const member = members[spot.member];
    const isYou = member && (you ? member.id === you : member.role === "owner");
    return member && !isYou ? [{ member: member.id, label: member.label, color: member.color, itemAt: spot.itemAt, idle }] : [];
  });
}

/** The spot of one person, wherever it is. */
export function spotOf(spots: Spots, runner: RunnerId, member: MemberId): Spot | undefined {
  return spots[spotId(runner, member)];
}
