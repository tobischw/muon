// Pins are each person's own (docs/multiplayer/protocol.md §5.1). This Mac's engine keeps them for
// its own threads. For a project on someone else's computer they stay on this Mac, layered over the
// threads its host sends, which carry nobody's pins. Pure.
import type { AgentId } from "@/lib/protocol";
import type { AgentState } from "./agents";

/** Threads pinned on this Mac though they run on someone else's computer. */
export type PersonalPins = Readonly<Record<AgentId, true>>;

/** `pins` with `threadId` pinned or not; the same object when that's so already. */
export function withPin(pins: PersonalPins, threadId: AgentId, pinned: boolean): PersonalPins {
  if (Boolean(pins[threadId]) === pinned) return pins;
  if (pinned) return { ...pins, [threadId]: true };
  const { [threadId]: _unpinned, ...rest } = pins;
  return rest;
}

/** The threads `before` pinned that `after` doesn't. */
export function unpinnedBetween(before: PersonalPins, after: PersonalPins): AgentId[] {
  return Object.keys(before).filter((id) => !after[id]);
}

/**
 * `agents` with the threads pinned here shown pinned, and those just unpinned here (`unpinned`)
 * not. Subagents are never pinned. The same object when nothing changes, so nothing re-renders.
 */
export function layerPins(
  agents: Record<AgentId, AgentState>,
  pins: PersonalPins,
  unpinned: readonly AgentId[] = [],
): Record<AgentId, AgentState> {
  const wanted = [...unpinned.filter((id) => !pins[id]).map((id) => [id, false] as const), ...Object.keys(pins).map((id) => [id, true] as const)];
  let layered: Record<AgentId, AgentState> | null = null;
  for (const [id, pinned] of wanted) {
    const agent = agents[id];
    if (!agent || agent.info.kind === "subagent" || agent.pinned === pinned) continue;
    layered ??= { ...agents };
    layered[id] = { ...agent, pinned };
  }
  return layered ?? agents;
}
