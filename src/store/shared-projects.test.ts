import { describe, expect, it } from "vitest";
import type { MemberInfo, ProjectEnvelope, ProjectPolicy } from "@/lib/protocol";
import { applyProjectEvents, NO_SHARED_PROJECTS } from "./shared-projects";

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

const ana: MemberInfo = { id: "m_ana", label: "Ana", name: "Ana Lopes", color: 3, role: "collaborator" };

function items(...events: ProjectEnvelope["event"][]): ProjectEnvelope[] {
  return events.map((event, i) => ({ seq: i + 1, projectId: "p_shop", at: i, event }));
}

describe("applyProjectEvents", () => {
  it("follows members, roles and policy", () => {
    const projects = applyProjectEvents(
      NO_SHARED_PROJECTS,
      items(
        { type: "shared", name: "shop-app", policy },
        { type: "memberJoined", member: ana },
        { type: "roleChanged", member: "m_ana", role: "approver" },
        { type: "policyChanged", policy: { ...policy, awayRuns: "host" } },
      ),
    );
    expect(projects.p_shop.name).toBe("shop-app");
    expect(projects.p_shop.members.m_ana.role).toBe("approver");
    expect(projects.p_shop.policy.awayRuns).toBe("host");
  });

  it("remembers people who left or were removed, so their messages keep a name", () => {
    const projects = applyProjectEvents(
      NO_SHARED_PROJECTS,
      items({ type: "shared", name: "shop-app", policy }, { type: "memberJoined", member: ana }, { type: "memberRemoved", member: "m_ana" }),
    );
    expect(projects.p_shop.members.m_ana).toBeUndefined();
    expect(projects.p_shop.former.m_ana).toEqual({ member: ana, removed: true });
  });

  it("follows a member's picture by hash, and its removal", () => {
    const hash = "9f2c4e1a7b3d5f60c8e2a4b6d8f0e1c3a5b7d9f1e3c5a7b9d1f3e5c7a9b1d3f5";
    const set = applyProjectEvents(
      NO_SHARED_PROJECTS,
      items({ type: "shared", name: "shop-app", policy }, { type: "memberJoined", member: ana }, { type: "avatarChanged", member: "m_ana", avatar: hash }),
    );
    expect(set.p_shop.members.m_ana.avatar).toBe(hash);
    const removed = applyProjectEvents(set, items({ type: "avatarChanged", member: "m_ana" }).map((i) => ({ ...i, seq: 9 })));
    expect(removed.p_shop.members.m_ana.avatar).toBeUndefined();
    // Someone who isn't in the project changes nothing.
    expect(applyProjectEvents(set, items({ type: "avatarChanged", member: "m_sam", avatar: hash }))).toEqual(set);
  });

  it("keeps invites until revoked, and a host's new name only as a suggestion", () => {
    const invite = { id: "i_1", role: "viewer", label: "Mom", expires: 9, uses: 1, admit: "confirm" } as const;
    const projects = applyProjectEvents(
      NO_SHARED_PROJECTS,
      items(
        { type: "shared", name: "shop-app", policy },
        { type: "inviteCreated", invite },
        { type: "inviteCreated", invite: { ...invite, id: "i_2" } },
        { type: "inviteRevoked", invite: "i_1" },
        { type: "hostRenamed", name: "Tobi's Studio" },
      ),
    );
    expect(projects.p_shop.invites.map((i) => i.id)).toEqual(["i_2"]);
    expect(projects.p_shop.hostRenamedTo).toBe("Tobi's Studio");
  });

  it("forgets an unshared project and ignores items for unknown ones", () => {
    const projects = applyProjectEvents(
      NO_SHARED_PROJECTS,
      [...items({ type: "shared", name: "shop-app", policy }, { type: "unshared" }), { seq: 9, projectId: "p_x", at: 0, event: { type: "memberJoined", member: ana } }],
    );
    expect(projects).toEqual({});
  });
});
