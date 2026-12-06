// Who's taking part in a thread (docs/multiplayer/ux.md §7): everyone who has written in it or run
// one of its turns, online or not. Separate from who's looking at it now. Pure.
import type { MemberId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";

/**
 * Everyone who has written in a thread or run one of its turns, in the order they first did, from
 * each message's `by` and each turn's loop owner. A message without `by` is the host's own user,
 * `owner`; when that isn't known, it's left out.
 */
export function participantsOf(agent: Pick<AgentState, "transcript" | "loops">, owner: MemberId | undefined): MemberId[] {
  const seen = new Set<MemberId>();
  const firsts: { member: MemberId; turn: number }[] = [];
  const note = (member: MemberId | undefined, turn: number) => {
    if (member === undefined || seen.has(member)) return;
    seen.add(member);
    firsts.push({ member, turn });
  };
  for (const item of agent.transcript) {
    if (item.kind === "user") note(item.by ?? owner, item.turn);
  }
  for (const [turn, loop] of Object.entries(agent.loops)) note(loop, Number(turn));
  // Stable: within a turn, whoever wrote comes before whoever ran it.
  return firsts.sort((a, b) => a.turn - b.turn).map((f) => f.member);
}
