import { describe, expect, it } from "vitest";
import { followLine, followStep, type Following } from "./follow";

const ana = { runner: "local", member: "m_ana", label: "Ana" };
const at = (agentId: string, itemAt: number) => ({ agentId, itemAt });

describe("followStep", () => {
  it("goes where they are, and again each time they move", () => {
    let { following, go } = followStep(null, { type: "follow", target: ana });
    expect(go).toBeNull();
    ({ following, go } = followStep(following, { type: "heard", place: at("t_1", 10), here: true }));
    expect(go).toEqual(at("t_1", 10));
    // The same place again (a heartbeat) doesn't move you.
    ({ following, go } = followStep(following, { type: "heard", place: at("t_1", 10), here: true }));
    expect(go).toBeNull();
    ({ following, go } = followStep(following, { type: "heard", place: at("t_2", 3), here: true }));
    expect(go).toEqual(at("t_2", 3));
    expect(following?.target).toEqual(ana);
  });

  it("stays put while they're idle or away from a transcript", () => {
    const following: Following = { target: ana, place: at("t_1", 10) };
    expect(followStep(following, { type: "heard", place: null, here: true })).toEqual({ following, go: null });
  });

  it("stops when you scroll or press Esc, and when they leave", () => {
    const following: Following = { target: ana, place: at("t_1", 10) };
    expect(followStep(following, { type: "stop" }).following).toBeNull();
    expect(followStep(following, { type: "heard", place: null, here: false }).following).toBeNull();
  });

  it("ignores news while following nobody", () => {
    expect(followStep(null, { type: "heard", place: at("t_1", 1), here: true })).toEqual({ following: null, go: null });
  });
});

describe("followLine", () => {
  it("says who, and how to stop", () => {
    expect(followLine("Ana")).toBe("Following Ana · Esc to stop");
  });
});
