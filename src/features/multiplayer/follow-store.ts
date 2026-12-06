// Who you're following, if anyone, and where that last took you (follow.ts, docs/multiplayer/ux.md §6).
import { create } from "zustand";
import { openAgent } from "@/features/workspace/open";
import { followStep, type FollowEvent, type FollowPlace, type FollowTarget, type Following } from "./follow";
import type { PresenceByRunner } from "./presence";
import { spotOf, type Spot, type Spots } from "./transcript-spots";

interface FollowState {
  following: Following;
  /** The last place following took you; `n` counts them, so a transcript scrolls once for each. */
  go: (FollowPlace & { n: number }) | null;
}

export const useFollow = create<FollowState>(() => ({ following: null, go: null }));

function dispatch(event: FollowEvent): void {
  const { following, go } = useFollow.getState();
  const step = followStep(following, event);
  if (!step.go) {
    useFollow.setState({ following: step.following });
    return;
  }
  // Into another transcript: open it; it scrolls to them once it shows.
  if (step.go.agentId !== following?.place?.agentId) openAgent(step.go.agentId);
  useFollow.setState({ following: step.following, go: { ...step.go, n: (go?.n ?? 0) + 1 } });
}

const placeOf = (spot: Spot | undefined): FollowPlace | null => (spot ? { agentId: spot.agentId, itemAt: spot.itemAt } : null);

/** Follow `target`, from `spot`, where they are now. */
export function startFollowing(target: FollowTarget, spot: Spot | undefined): void {
  dispatch({ type: "follow", target });
  dispatch({ type: "heard", place: placeOf(spot), here: true });
}

/** Stop following; whether you were. */
export function stopFollowing(): boolean {
  if (!useFollow.getState().following) return false;
  dispatch({ type: "stop" });
  return true;
}

/** Each presence update: they may have moved, or left. */
export function followHeard(byRunner: PresenceByRunner, spots: Spots): void {
  const target = useFollow.getState().following?.target;
  if (!target) return;
  const here = (byRunner[target.runner] ?? []).some((entry) => entry.member === target.member);
  dispatch({ type: "heard", place: placeOf(spotOf(spots, target.runner, target.member)), here });
}
