import { describe, expect, it } from "vitest";
import type { MemberInfo, RunnerSummary } from "@/lib/protocol";
import type { AgentState, TranscriptItem } from "@/store/agents";
import type { SharedProject } from "@/store/shared-projects";
import {
  approvalControls,
  authorName,
  authorOf,
  canManage,
  computerLabel,
  computerTooltip,
  computerOf,
  hasSeveralAuthors,
  initials,
  mayOpenTerminal,
  memberControls,
  pausedActions,
  pausedLine,
  ranElsewhere,
  roleIn,
  ROLE_LINE,
  sharedComposer,
} from "./people";

const tobi: MemberInfo = { id: "m_tobi", label: "Tobi", name: "Tobias", color: 1, role: "owner" };
const ana: MemberInfo = { id: "m_ana", label: "Ana", name: "Ana Lopes", color: 3, role: "approver" };
const sam: MemberInfo = { id: "m_sam", label: "Sam", name: "Sam", color: 5, role: "collaborator" };

const project: SharedProject = {
  id: "p_shop",
  name: "shop-app",
  policy: {} as SharedProject["policy"],
  members: { m_tobi: tobi, m_ana: ana },
  former: { m_sam: { member: sam, removed: true } },
  invites: [],
  hostRenamedTo: null,
};

const thisMac: RunnerSummary = {
  id: "local",
  name: "This computer",
  url: "",
  local: true,
  isDefault: true,
  state: "connected",
  kind: "own",
  projects: [{ id: "p_mine", name: "mine" }],
};
const tobisMac: RunnerSummary = {
  id: "r_1",
  name: "Tobi's Mac",
  url: "wss://x",
  local: false,
  isDefault: false,
  state: "connected",
  kind: "shared",
  you: ana,
  projects: [{ id: "p_shop", name: "shop-app" }],
};

describe("computerOf", () => {
  it("names the computer only once a project is shared", () => {
    const runners = [thisMac, tobisMac];
    expect(computerOf("p_alone", runners)).toBeNull();
    expect(computerOf("p_mine", runners)).toMatchObject({ name: "This Mac", mine: true, offline: false });
    expect(computerLabel(computerOf("p_shop", runners)!)).toBe("Tobi's Mac");
    const offline = computerOf("p_shop", [{ ...tobisMac, state: "unreachable" }])!;
    expect(computerLabel(offline)).toBe("Tobi's Mac · offline");
  });

  it("says a server runs in a sandbox when it says so", () => {
    expect(computerTooltip(computerOf("p_shop", [tobisMac])!)).not.toMatch(/sandbox/);
    expect(computerTooltip(computerOf("p_shop", [{ ...tobisMac, sandboxed: true }])!)).toMatch(/runs in a sandbox\.$/);
  });
});

describe("authorOf", () => {
  it("says You for your own messages and names everyone else by their label", () => {
    // On Tobi's Mac, as Ana.
    expect(authorName(authorOf("m_ana", "m_ana", project))).toBe("You");
    expect(authorName(authorOf(undefined, "m_ana", project))).toBe("Tobi");
    expect(authorName(authorOf("m_sam", "m_ana", project))).toBe("Sam (removed)");
    // On your own Mac, as its owner.
    expect(authorName(authorOf(undefined, null, project))).toBe("You");
    expect(authorName(authorOf("m_tobi", null, project))).toBe("You");
    expect(authorName(authorOf("m_ana", null, project))).toBe("Ana");
    expect(authorName(authorOf("m_who", null, project))).toBe("Someone");
  });
});

describe("hasSeveralAuthors", () => {
  const user = (by?: string): TranscriptItem => ({ kind: "user", turn: 1, text: "", attachments: [], key: "1", at: 0, ...(by ? { by } : {}) });
  it("is false until a second person writes", () => {
    expect(hasSeveralAuthors([user(), user()])).toBe(false);
    expect(hasSeveralAuthors([user(), user("m_ana")])).toBe(true);
    expect(hasSeveralAuthors([user("m_ana"), user("m_ana")])).toBe(false);
  });
});

describe("ranElsewhere", () => {
  it("is whoever's Muon ran the turn, unless it was yours or the host's", () => {
    const agent = { loops: { 1: "m_ana", 2: "m_sam" } } as unknown as AgentState;
    expect(ranElsewhere(agent, 1, "m_ana")).toBeNull();
    expect(ranElsewhere(agent, 2, "m_ana")).toBe("m_sam");
    expect(ranElsewhere(agent, 3, "m_ana")).toBeNull();
  });
});

describe("roles", () => {
  it("knows your role: owner on your own Mac, the host's word elsewhere", () => {
    expect(roleIn("p_mine", [thisMac], undefined)).toBe("owner");
    expect(roleIn("p_shop", [tobisMac], project)).toBe("approver");
    expect(roleIn("p_alone", [thisMac], undefined)).toBeNull();
  });

  it("gives admins the controls, and only the owner makes admins", () => {
    expect(memberControls("approver")).toEqual({ invite: false, assignable: [], remove: false });
    expect(memberControls("admin").assignable).toEqual(["viewer", "commenter", "collaborator", "approver"]);
    expect(memberControls("owner").assignable).toContain("admin");
    expect(canManage("admin", ana)).toBe(true);
    expect(canManage("admin", { ...ana, role: "admin" })).toBe(false);
    expect(canManage("owner", tobi)).toBe(false);
  });

  it("says what each role allows in one plain line", () => {
    expect(ROLE_LINE.viewer).toBe("Can see threads, diffs and files.");
  });
});

describe("paused turns", () => {
  const paused = { turn: 2, reason: "loopGone" as const, loop: "m_ana", at: 0 };
  it("offers Resume to the loop owner and Continue to others who can send", () => {
    expect(pausedActions(paused, "m_ana", "collaborator")).toEqual({ resume: true, takeOver: false, stop: true });
    expect(pausedActions(paused, "m_sam", "collaborator")).toEqual({ resume: false, takeOver: true, stop: true });
    expect(pausedActions(paused, "m_sam", "viewer")).toEqual({ resume: false, takeOver: false, stop: false });
  });

  it("says why it paused", () => {
    expect(pausedLine(paused, "Ana", "14:02")).toBe("Paused · Ana's Muon went offline at 14:02");
    expect(pausedLine({ ...paused, reason: "budget" }, "You", "")).toBe("Paused · your limit for today is used up");
  });
});

it("makes initials from up to two words", () => {
  expect(initials("Ana Lopes")).toBe("AL");
  expect(initials("Mom")).toBe("M");
});

describe("sharedComposer", () => {
  const theirs = computerOf("p_shop", [tobisMac]);
  it("names the computer, and is off without a role that sends or a provider", () => {
    expect(sharedComposer(theirs, "collaborator", true, "shop-app")).toEqual({ placeholder: "Message the agent on Tobi's Mac", blocked: null });
    expect(sharedComposer(theirs, "viewer", true, "shop-app").blocked).toBe("Needs the Collaborator role in shop-app.");
    expect(sharedComposer(theirs, "collaborator", false, "shop-app").blocked).toBe("Add a provider to message agents. Your turns use your own keys.");
  });
  it("leaves your own Mac's composer alone", () => {
    expect(sharedComposer(computerOf("p_mine", [thisMac]), "owner", false, "mine")).toEqual({ placeholder: null, blocked: null });
    expect(sharedComposer(null, null, false, "x")).toEqual({ placeholder: null, blocked: null });
  });
});

describe("mayOpenTerminal", () => {
  it("lets only the owner open one on someone else's computer, and admins on a sandboxed host that allows it", () => {
    const admins = { shell: "admin" } as SharedProject["policy"];
    const theirs = computerOf("p_shop", [tobisMac]);
    const sandboxed = computerOf("p_shop", [{ ...tobisMac, sandboxed: true }]);
    expect(mayOpenTerminal(computerOf("p_mine", [thisMac]), "owner", undefined)).toBe(true);
    expect(mayOpenTerminal(null, null, undefined)).toBe(true);
    expect(mayOpenTerminal(theirs, "admin", admins)).toBe(false);
    expect(mayOpenTerminal(sandboxed, "admin", admins)).toBe(true);
    expect(mayOpenTerminal(sandboxed, "approver", admins)).toBe(false);
    expect(mayOpenTerminal(sandboxed, "admin", { shell: "owner" } as SharedProject["policy"])).toBe(false);
    expect(mayOpenTerminal(theirs, "owner", undefined)).toBe(true);
  });
});

describe("approvalControls", () => {
  it("gives the buttons to approvers only, on someone else's computer", () => {
    const theirs = computerOf("p_shop", [tobisMac]);
    expect(approvalControls(theirs, "collaborator")).toEqual({ answer: false, always: false, autoAllow: false });
    expect(approvalControls(theirs, "approver")).toEqual({ answer: true, always: false, autoAllow: false });
    expect(approvalControls(null, null)).toEqual({ answer: true, always: true, autoAllow: true });
  });
});
