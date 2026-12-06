import { describe, expect, it } from "vitest";
import type { EngineEvent } from "@/lib/protocol";
import { currentWaiting, NO_REQUESTS, reduceRequests } from "./requests";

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

describe("reduceRequests", () => {
  it("lists each waiting device once, until it's let in, denied or lapses", () => {
    let state = reduceRequests(NO_REQUESTS, { type: "event", event: waiting("d_1") });
    state = reduceRequests(state, { type: "event", event: waiting("d_1") });
    state = reduceRequests(state, { type: "event", event: waiting("d_2", 10) });
    expect(state.waiting.map((w) => w.device)).toEqual(["d_1", "d_2"]);
    expect(currentWaiting(state, 50).map((w) => w.device)).toEqual(["d_1"]);
    state = reduceRequests(state, { type: "settled", device: "d_1" });
    expect(state.waiting.map((w) => w.device)).toEqual(["d_2"]);
  });

  it("keeps one offer per turn until it's claimed or dismissed", () => {
    const offer: EngineEvent = { type: "turnOffer", runner: "r_1", agentId: "t_1", turn: 2, reason: "schedule" };
    let state = reduceRequests(NO_REQUESTS, { type: "event", event: offer });
    state = reduceRequests(state, { type: "event", event: offer });
    expect(state.offers).toHaveLength(1);
    state = reduceRequests(state, { type: "offerDone", agentId: "t_1", turn: 2 });
    expect(state.offers).toEqual([]);
  });
});
