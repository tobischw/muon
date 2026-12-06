import { describe, expect, it } from "vitest";
import type { PresenceEntry, PresencePlace } from "@/lib/protocol";
import { IDLE_MS, peopleHere } from "./presence";
import { foldSpots, NO_SPOTS, spotsIn, transcriptPlace } from "./transcript-spots";

const NOW = 1_000_000;
const view = (thread: string): PresencePlace => ({ kind: "thread", project: "p_shop", thread, selection: [] });
const at = (agent: string, itemAt: number): PresencePlace => ({ ...view(agent), itemAt });

const entry = (member: string, when: number, seen?: PresencePlace, focus?: PresencePlace): PresenceEntry => ({
  member,
  device: `d_${member}`,
  at: when,
  ...(seen ? { view: seen } : {}),
  ...(focus ? { focus } : {}),
});

describe("transcriptPlace", () => {
  it("reads a transcript place from a focus, and nothing else", () => {
    expect(transcriptPlace(at("t_1", 42))).toEqual({ agentId: "t_1", itemAt: 42 });
    expect(transcriptPlace(view("t_1"))).toBeNull();
    expect(transcriptPlace({ kind: "file", thread: "t_1", path: "a.ts", selection: [], itemAt: 1 })).toBeNull();
    expect(transcriptPlace(undefined)).toBeNull();
  });
});

describe("foldSpots", () => {
  it("keeps where someone is, and where they were once they go idle", () => {
    const here = foldSpots(NO_SPOTS, "local", [entry("m_ana", NOW, view("t_1"), at("t_1", 42))]);
    expect(Object.values(here)).toEqual([{ runner: "local", member: "m_ana", agentId: "t_1", itemAt: 42 }]);
    // Away from her window: no view, and her spot stays.
    const idle = foldSpots(here, "local", [entry("m_ana", NOW + 1)]);
    expect(idle).toEqual(here);
  });

  it("drops a spot when they look at something else, or leave", () => {
    const here = foldSpots(NO_SPOTS, "local", [entry("m_ana", NOW, view("t_1"), at("t_1", 42))]);
    expect(foldSpots(here, "local", [entry("m_ana", NOW, { kind: "diff", project: "p_shop", thread: "t_1", selection: [] })])).toEqual({});
    expect(foldSpots(here, "local", [])).toEqual({});
  });

  it("leaves other hosts' spots alone", () => {
    const here = foldSpots(NO_SPOTS, "r_1", [entry("m_ana", NOW, view("t_1"), at("t_1", 42))]);
    expect(foldSpots(here, "local", [])).toEqual(here);
  });
});

describe("spotsIn", () => {
  it("shows the people in a transcript, faded once they're idle", () => {
    const entries = [entry("m_ana", NOW, view("t_1"), at("t_1", 42)), entry("m_sam", NOW, view("t_2"), at("t_2", 7))];
    const spots = foldSpots(NO_SPOTS, "local", entries);
    const active = spotsIn(spots, peopleHere({ local: entries }), "t_1", NOW);
    expect(active.map((s) => [s.person.member, s.idle])).toEqual([["m_ana", false]]);

    const later = foldSpots(spots, "local", [entry("m_ana", NOW + 5)]);
    const idle = spotsIn(later, peopleHere({ local: [entry("m_ana", NOW + 5)] }), "t_1", NOW + 10);
    expect(idle.map((s) => [s.person.member, s.idle])).toEqual([["m_ana", true]]);
    // Silent too long: still faded, until the host drops them.
    const stale = spotsIn(spots, peopleHere({ local: entries }), "t_1", NOW + IDLE_MS);
    expect(stale.map((s) => s.idle)).toEqual([true]);
  });
});
