import { describe, expect, it } from "vitest";
import type { MemberInfo, PresencePlace, Role } from "@/lib/protocol";
import { IDLE_MS, type PersonHere } from "./presence";
import { devicesLine, placeLine, placeTarget, presenceStack, sharedTabLabel, whereaboutsLine, type StackInput } from "./presence-stack";

const NOW = 1_000_000;

const member = (id: string, label: string, role: Role = "collaborator"): MemberInfo => ({ id, label, name: label, color: 1, role });
const place = (kind: PresencePlace["kind"], extra: Partial<PresencePlace> = {}): PresencePlace => ({ kind, project: "p_shop", selection: [], ...extra });
const here = (id: string, at: number, view: PresencePlace | null = place("project"), runner = "r_1"): PersonHere => ({
  member: id,
  runner,
  view,
  typing: null,
  at,
  devices: [`d_${id}`],
});

const members = Object.fromEntries(
  [member("m_tobi", "Tobi", "owner"), member("m_ana", "Ana"), member("m_sam", "Sam"), member("m_bo", "Bo"), member("m_cy", "Cy"), member("m_di", "Di"), member("m_ed", "Ed")].map(
    (m) => [m.id, m],
  ),
);

const input = (people: PersonHere[], extra: Partial<StackInput> = {}): StackInput => ({ people, members, projectId: "p_shop", runner: "r_1", you: "m_ana", now: NOW, ...extra });

describe("presenceStack", () => {
  it("puts active people first, then the most recently heard of, and leaves you out", () => {
    const stack = presenceStack(
      input([
        here("m_ana", NOW),
        here("m_sam", NOW - IDLE_MS - 1),
        here("m_bo", NOW - 3_000),
        here("m_tobi", NOW - 1_000),
        here("m_cy", NOW - 2_000, null),
      ]),
    );
    expect(stack.shown.map((p) => [p.member.label, p.where])).toEqual([
      ["Tobi", "here"],
      ["Bo", "here"],
      ["Cy", "idle"],
      ["Sam", "idle"],
    ]);
    expect(stack.more).toBe(0);
  });

  it("tells someone in another project on the same computer from someone idle", () => {
    const stack = presenceStack(input([here("m_sam", NOW, place("thread", { project: "p_blog" })), here("m_bo", NOW - 1, place("project"))]));
    expect(stack.shown.map((p) => [p.member.label, p.where])).toEqual([
      ["Bo", "here"],
      ["Sam", "elsewhere"],
    ]);
  });

  it("leaves out people on other computers and people not in the project", () => {
    const stack = presenceStack(input([here("m_sam", NOW, place("project"), "r_2"), here("m_stranger", NOW)]));
    expect(stack.shown).toEqual([]);
  });

  it("leaves out the owner on your own Mac, where you are the owner", () => {
    const people = [here("m_tobi", NOW, place("project"), "local"), here("m_sam", NOW, place("project"), "local")];
    const stack = presenceStack(input(people, { you: null, runner: "local" }));
    expect(stack.shown.map((p) => p.member.label)).toEqual(["Sam"]);
  });

  it("shows four and counts the rest", () => {
    const people = ["m_sam", "m_bo", "m_cy", "m_di", "m_ed", "m_tobi"].map((id, i) => here(id, NOW - i * 100));
    const stack = presenceStack(input(people));
    expect(stack.shown.map((p) => p.member.label)).toEqual(["Sam", "Bo", "Cy", "Di"]);
    expect(stack.more).toBe(2);
  });
});

describe("placeLine", () => {
  const title = (id: string) => (id === "t_1" ? "Fix login redirect" : undefined);

  it("names the thread, then the part of it", () => {
    expect(placeLine(place("thread", { thread: "t_1" }), title)).toBe("Viewing Fix login redirect");
    expect(placeLine(place("diff", { thread: "t_1" }), title)).toBe("Viewing Fix login redirect · the diff");
    expect(placeLine(place("file", { thread: "t_1", path: "src/auth/login.ts" }), title)).toBe("Viewing Fix login redirect · login.ts");
  });

  it("says less when it knows less", () => {
    expect(placeLine(place("thread", { thread: "t_9" }), title)).toBe("Viewing a thread");
    expect(placeLine(place("diff", { thread: "t_9" }), title)).toBe("Viewing the diff");
    expect(placeLine(place("file"), title)).toBe("Viewing a file");
    expect(placeLine(place("page", { path: "/cart" }), title)).toBe("Viewing a page");
    expect(placeLine(place("project"), title)).toBe("Viewing the project");
    expect(placeLine(null, title)).toBe("Idle");
  });
});

describe("whereaboutsLine", () => {
  it("says what they're viewing here, else where they are", () => {
    const title = () => "Fix login redirect";
    const [bo, sam, cy] = presenceStack(
      input([here("m_bo", NOW, place("diff", { thread: "t_1" })), here("m_sam", NOW - 1, place("project", { project: "p_blog" })), here("m_cy", NOW - IDLE_MS)]),
    ).shown;
    expect(whereaboutsLine(bo, title)).toBe("Viewing Fix login redirect · the diff");
    expect(whereaboutsLine(sam, title)).toBe("In another project");
    expect(whereaboutsLine(cy, title)).toBe("Idle");
  });
});

describe("sharedTabLabel", () => {
  it("says the project is shared, and who else is in it", () => {
    expect(sharedTabLabel(0)).toBe("Shared");
    expect(sharedTabLabel(1)).toBe("Shared · 1 other here");
    expect(sharedTabLabel(3)).toBe("Shared · 3 others here");
  });
});

describe("placeTarget", () => {
  it("opens their thread and the panel they have open in it", () => {
    expect(placeTarget(place("thread", { thread: "t_1" }))).toEqual({ thread: "t_1", panel: null });
    expect(placeTarget(place("diff", { thread: "t_1", path: "a.ts" }))).toEqual({ thread: "t_1", panel: { kind: "file", agentId: "t_1", path: "a.ts", view: "changes" } });
    expect(placeTarget(place("diff", { thread: "t_1" }))).toEqual({ thread: "t_1", panel: { kind: "sourceControl", rootId: "t_1" } });
    expect(placeTarget(place("file", { thread: "t_1", path: "a.ts" }))).toEqual({ thread: "t_1", panel: { kind: "file", agentId: "t_1", path: "a.ts" } });
  });

  it("goes nowhere in particular without a thread", () => {
    expect(placeTarget(place("project"))).toEqual({ thread: null, panel: null });
    expect(placeTarget(place("page", { path: "/cart" }))).toEqual({ thread: null, panel: null });
    expect(placeTarget(null)).toEqual({ thread: null, panel: null });
  });
});

describe("devicesLine", () => {
  it("mentions devices only when there are several", () => {
    expect(devicesLine(here("m_sam", NOW))).toBeNull();
    expect(devicesLine({ ...here("m_sam", NOW), devices: ["d_1", "d_2"] })).toBe("2 devices");
  });
});
