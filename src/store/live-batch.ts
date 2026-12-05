// Live engine events arrive a token at a time. Applied one by one, each would be its own store
// update and re-run every selector in the app; instead they're gathered and applied together,
// at most once per animation frame.
import type { Envelope } from "@/lib/protocol";
import { applyEvent, type AgentsState } from "./agents";

/** A live event that was applied, with the state from just before it. */
export interface AppliedEvent {
  env: Envelope;
  before: AgentsState;
}

/**
 * Applies `envs` in order, keeping the state from before each so listeners see every event as if
 * it had been applied alone. Events the state already holds (by seq) are left out. Pure.
 */
export function foldLive(state: AgentsState, envs: readonly Envelope[]): { state: AgentsState; applied: AppliedEvent[] } {
  const applied: AppliedEvent[] = [];
  for (const env of envs) {
    if (env.seq <= state.lastSeq) continue;
    applied.push({ env, before: state });
    state = applyEvent(state, env);
  }
  return { state, applied };
}

/** Runs `run` later; returns how to cancel that. */
export type Schedule = (run: () => void) => () => void;

/** A hidden window gets no animation frames; past this, a timer applies what's waiting anyway. */
const HIDDEN_FALLBACK_MS = 100;

/** The next animation frame, or a timer if no frame comes (the window is hidden). */
export const nextFrame: Schedule = (run) => {
  let pending = true;
  const once = () => {
    if (!pending) return;
    cancel();
    run();
  };
  const frame = requestAnimationFrame(once);
  const timer = setTimeout(once, HIDDEN_FALLBACK_MS);
  const cancel = () => {
    pending = false;
    cancelAnimationFrame(frame);
    clearTimeout(timer);
  };
  return cancel;
};

export interface Batcher<T> {
  push: (item: T) => void;
  /** Hands over what's waiting now instead of at the next tick. */
  flush: () => void;
  /** Drops what's waiting and stops. */
  dispose: () => void;
}

/** Gathers pushed items and hands them to `flush` together, once per `schedule` tick. */
export function createBatcher<T>(flush: (items: T[]) => void, schedule: Schedule): Batcher<T> {
  let waiting: T[] = [];
  let cancel: (() => void) | null = null;
  const run = () => {
    cancel = null;
    const items = waiting;
    waiting = [];
    if (items.length > 0) flush(items);
  };
  return {
    push: (item) => {
      waiting.push(item);
      cancel ??= schedule(run);
    },
    flush: () => {
      cancel?.();
      run();
    },
    dispose: () => {
      cancel?.();
      cancel = null;
      waiting = [];
    },
  };
}
