import { describe, expect, it } from "vitest";
import { LOCAL_RUNNER, type MemberInfo, type PresenceEntry, type PresencePlace, type ProjectEnvelope, type ProjectPolicy } from "@/lib/protocol";
import { applyProjectEvents, NO_SHARED_PROJECTS } from "@/store/shared-projects";
import {
  avatarRow,
  connectedTo,
  hereCount,
  hereLabel,
  IDLE_MS,
  isActive,
  lookingAt,
  memberDevices,
  membersLookingAt,
  memberStatus,
  peopleHere,
  statusLine,
  typingLine,
  viewingLine,
} from "./presence";

const place = (kind: PresencePlace["kind"], extra: Partial<PresencePlace> = {}): PresencePlace => ({ kind, project: "p_shop", selection: [], ...extra });

const entry = (member: string, device: string, at: number, view?: PresencePlace, typing?: string): PresenceEntry => ({
  member,
  device,
  at,
  ...(view ? { view } : {}),
  ...(typing ? { typing } : {}),
});

const NOW = 1_000_000;

describe("peopleHere", () => {
  it("puts a member's devices together, the most recent view winning", () => {
    const people = peopleHere({
      r_1: [
        entry("m_ana", "d_laptop", NOW - 5_000, place("diff", { thread: "t_1" })),
        entry("m_ana", "d_desk", NOW - 1_000, place("file", { thread: "t_2", path: "src/cart.ts" })),
        entry("m_sam", "d_sam", NOW - 1_000, place("project")),
      ],
    });
    const ana = people.find((p) => p.member === "m_ana")!;
    expect(people).toHaveLength(2);
    expect(ana.view?.kind).toBe("file");
    expect(ana.at).toBe(NOW - 1_000);
    expect(ana.devices).toEqual(["d_desk", "d_laptop"]);
  });

  it("keeps a view from an older device while the newest is idle", () => {
    const [ana] = peopleHere({
      r_1: [entry("m_ana", "d_laptop", NOW - 5_000, place("diff", { thread: "t_1" })), entry("m_ana", "d_phone", NOW - 1_000)],
    });
    expect(ana.view?.kind).toBe("diff");
    expect(ana.at).toBe(NOW - 5_000);
  });

  it("takes typing from any device", () => {
    const [ana] = peopleHere({
      r_1: [entry("m_ana", "d_1", NOW, place("thread", { thread: "t_1" })), entry("m_ana", "d_2", NOW - 10, undefined, "t_1")],
    });
    expect(ana.typing).toBe("t_1");
  });

  it("keeps each host's people apart", () => {
    const people = peopleHere({ r_1: [entry("m_ana", "d_1", NOW)], local: [entry("m_ana", "d_1", NOW)] });
    expect(people.map((p) => p.runner).sort()).toEqual(["local", "r_1"]);
  });
});

describe("fading", () => {
  const ana = (at: number, view: PresencePlace | null = place("project")) => ({ member: "m_ana", runner: "r_1", view, typing: null, at, devices: ["d_1"] });

  it("fades 30 seconds after the last news", () => {
    expect(isActive(ana(NOW - IDLE_MS + 1), NOW)).toBe(true);
    expect(isActive(ana(NOW - IDLE_MS), NOW)).toBe(false);
  });

  it("is never active without a view", () => {
    expect(isActive(ana(NOW, null), NOW)).toBe(false);
  });

  it("drops faded people from rows and counts", () => {
    const people = [ana(NOW - IDLE_MS - 1, place("thread", { thread: "t_1" })), { ...ana(NOW, place("thread", { thread: "t_1" })), member: "m_sam" }];
    expect(lookingAt(people, NOW, { project: "p_shop", thread: "t_1" }).map((p) => p.member)).toEqual(["m_sam"]);
    expect(hereCount(people, NOW, "p_shop")).toBe(1);
    expect(hereCount(people, NOW, "p_blog")).toBe(0);
  });

  it("says where a member stands", () => {
    expect(memberStatus(ana(NOW), false, NOW)).toBe("online");
    expect(memberStatus(ana(NOW - IDLE_MS), false, NOW)).toBe("idle");
    expect(memberStatus(ana(NOW, null), false, NOW)).toBe("idle");
    expect(memberStatus(undefined, true, NOW)).toBe("idle");
    expect(memberStatus(undefined, false, NOW)).toBe("offline");
  });

  it("counts everyone connected to a host, faded or not", () => {
    const people = [ana(NOW - IDLE_MS * 2), { ...ana(NOW), member: "m_sam", runner: "local" }];
    expect(connectedTo(people, "r_1")).toBe(1);
    expect(connectedTo(people, "r_2")).toBe(0);
  });
});

describe("avatarRow", () => {
  it("shows up to three, then how many more", () => {
    expect(avatarRow(["a", "b"])).toEqual({ shown: ["a", "b"], more: 0 });
    expect(avatarRow(["a", "b", "c"])).toEqual({ shown: ["a", "b", "c"], more: 0 });
    expect(avatarRow(["a", "b", "c", "d", "e"])).toEqual({ shown: ["a", "b", "c"], more: 2 });
  });
});

describe("hereLabel", () => {
  it("counts you in, and shows only while someone else is here", () => {
    expect(hereLabel(0)).toBeNull();
    expect(hereLabel(1)).toBe("2 here");
    expect(hereLabel(3)).toBe("4 here");
  });
});

describe("typingLine", () => {
  it("names who's typing in one line", () => {
    expect(typingLine([])).toBeNull();
    expect(typingLine(["Ana"])).toBe("Ana is typing");
    expect(typingLine(["Ana", "Sam"])).toBe("Ana and Sam are typing");
    expect(typingLine(["Ana", "Sam", "Kim"])).toBe("Ana, Sam and Kim are typing");
    expect(typingLine(["Ana", "Sam", "Kim", "Lee"])).toBe("Ana, Sam and 2 others are typing");
  });
});

describe("viewingLine", () => {
  const titles = (id: string) => (id === "t_1" ? "Fix cart tax" : undefined);

  it("says what someone is looking at", () => {
    expect(viewingLine(place("diff"), titles)).toBe("Viewing the diff");
    expect(viewingLine(place("file", { path: "src/cart.ts" }), titles)).toBe("Viewing cart.ts");
    expect(viewingLine(place("thread", { thread: "t_1" }), titles)).toBe("Viewing Fix cart tax");
    expect(viewingLine(place("thread", { thread: "t_9" }), titles)).toBe("Viewing a thread");
    expect(viewingLine(place("page", { path: "/cart" }), titles)).toBe("Viewing a page");
    expect(viewingLine(null, titles)).toBe("Idle");
  });

  it("names the view in the members panel only for this project", () => {
    expect(statusLine("online", place("diff"), "p_shop", titles)).toBe("Viewing the diff");
    expect(statusLine("online", place("diff"), "p_blog", titles)).toBe("Online");
    expect(statusLine("offline", null, "p_shop", titles)).toBe("Offline");
  });
});

describe("memberDevices", () => {
  it("lists the devices here first, then the rest the host listed", () => {
    expect(memberDevices(["d_2"], ["d_1", "d_2"])).toEqual([
      { device: "d_2", here: true },
      { device: "d_1", here: false },
    ]);
  });
});

describe("membersLookingAt", () => {
  const policy: ProjectPolicy = {
    turns: "members",
    awayRuns: "wait",
    floor: "autoEdit",
    selfApprove: false,
    inviteMaxRole: "approver",
    budgets: { members: {} },
    keepCopies: false,
    allowGitFetch: "collaborator",
    shell: "owner",
    discoverable: false,
  };
  const owner: MemberInfo = { id: "m_tobi", label: "Tobi", name: "Tobi", color: 7, role: "owner" };
  const ana: MemberInfo = { id: "m_ana", label: "Ana", name: "Ana", color: 3, role: "collaborator" };
  // What this Mac's hub folds in for a project it shares, as it does at launch: no seq, no author.
  const seeded = (event: ProjectEnvelope["event"]): ProjectEnvelope => ({ seq: 0, projectId: "p_shop", at: 1, event });
  const shared = applyProjectEvents(NO_SHARED_PROJECTS, [
    seeded({ type: "shared", name: "shop", policy }),
    seeded({ type: "memberJoined", member: owner }),
    seeded({ type: "memberJoined", member: ana }),
  ]);

  it("shows a member on the thread they look at, on the Mac that shares it", () => {
    // The host's own presence, under this Mac's runner, with the project it placed the view in.
    const people = peopleHere({ [LOCAL_RUNNER]: [entry("m_ana", "d_ana", NOW - 1_000, place("thread", { thread: "t_1" }))] });
    const shown = membersLookingAt(people, NOW, shared.p_shop, { project: "p_shop", thread: "t_1" });
    expect(shown.map((s) => s.member.label)).toEqual(["Ana"]);
    expect(membersLookingAt(people, NOW, shared.p_shop, { project: "p_shop", thread: "t_2" })).toEqual([]);
  });

  it("shows nobody before the project is shared, nor anyone who isn't a member", () => {
    const people = peopleHere({ [LOCAL_RUNNER]: [entry("m_kim", "d_kim", NOW, place("thread", { thread: "t_1" }))] });
    expect(membersLookingAt(people, NOW, shared.p_shop, { project: "p_shop" })).toEqual([]);
    const anaHere = peopleHere({ [LOCAL_RUNNER]: [entry("m_ana", "d_ana", NOW, place("project"))] });
    expect(membersLookingAt(anaHere, NOW, undefined, { project: "p_shop" })).toEqual([]);
  });
});
