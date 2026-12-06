import { describe, expect, it } from "vitest";
import type { EngineEvent } from "@/lib/protocol";
import { currentWaiting, NO_REQUESTS, reduceRequests, type RequestsAction } from "./requests";

const waiting = (device: string, expires = 100): EngineEvent => ({
  type: "waiting",
  runner: "local",
  projectId: "p_shop",
  device,
  label: "Mom",
  role: "collaborator",
  code: "482 913",
  expires,
});

const arrived = (event: EngineEvent, at = 0): RequestsAction => ({ type: "event", event, at });

describe("reduceRequests", () => {
  it("lists each waiting device once, until it's let in, denied or lapses", () => {
    let state = reduceRequests(NO_REQUESTS, arrived(waiting("d_1")));
    state = reduceRequests(state, arrived(waiting("d_1"), 5));
    state = reduceRequests(state, arrived(waiting("d_2", 10)));
    expect(state.waiting.map((w) => w.device)).toEqual(["d_1", "d_2"]);
    expect(state.waiting[0].since).toBe(5);
    expect(currentWaiting(state, 50).map((w) => w.device)).toEqual(["d_1"]);
    state = reduceRequests(state, { type: "settled", device: "d_1" });
    expect(state.waiting.map((w) => w.device)).toEqual(["d_2"]);
  });

  it("drops a request another device or admin handled", () => {
    let state = reduceRequests(NO_REQUESTS, arrived(waiting("d_1")));
    state = reduceRequests(state, arrived({ type: "waitingEnded", runner: "local", projectId: "p_shop", device: "d_1" }));
    expect(state.waiting).toEqual([]);
  });

  it("keeps one offer per turn until it's claimed or dismissed", () => {
    const offer: EngineEvent = { type: "turnOffer", runner: "r_1", agentId: "t_1", turn: 2, reason: "schedule" };
    let state = reduceRequests(NO_REQUESTS, arrived(offer));
    state = reduceRequests(state, arrived(offer));
    expect(state.offers).toHaveLength(1);
    state = reduceRequests(state, { type: "offerDone", agentId: "t_1", turn: 2 });
    expect(state.offers).toEqual([]);
  });
});
