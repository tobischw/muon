// Connects the agents store to the engine: replay history, then follow live events.
import { api, onAgentEvent } from "@/lib/api";
import type { Envelope } from "@/lib/protocol";
import type { AgentsState } from "./agents";
import { useAgents } from "./agents-store";
import { createBatcher, nextFrame } from "./live-batch";

/** Called for each live event with the state from just before it was applied. */
export type LiveListener = (env: Envelope, before: AgentsState) => void;

/**
 * Subscribes before taking the snapshot so nothing is missed; events that arrive
 * meanwhile are buffered and applied after it. Those the snapshot already holds are dropped by
 * seq: the snapshot's `lastSeq`, since a merged delta keeps the seq of its first part.
 * Live events are applied in batches, at most one store update per frame.
 * `onLive` sees only events that happen after boot, never replayed history.
 */
export async function startSync(onLive: LiveListener): Promise<() => void> {
  let buffer: Envelope[] | null = [];

  const applyLive = (envs: Envelope[]) => {
    for (const { env, before } of useAgents.getState().applyLive(envs)) onLive(env, before);
  };
  const live = createBatcher(applyLive, nextFrame);

  const unlisten = await onAgentEvent((env) => (buffer ? buffer.push(env) : live.push(env)));

  useAgents.getState().applySnapshot(await api.snapshot());
  const pending = buffer;
  buffer = null;
  applyLive(pending);
  return () => {
    unlisten();
    live.dispose();
  };
}
