import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, MemberInfo, ProjectPolicy, RunnerSummary } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentState } from "@/store/agents";
import type { SharedProject } from "@/store/shared-projects";
import { askedYou, involvesYou, isNewsForYou, mayApprove, remindsYou, viewerIn, waitsOnYou, type Viewer } from "./for-you";

const TOBI = "m_tobi";
const ANA = "m_ana";
const SAM = "m_sam";

const member = (id: string, label: string, role: MemberInfo["role"]): MemberInfo => ({ id, label, name: label, color: 0, role });

const policy = { selfApprove: false } as ProjectPolicy;

const shop: SharedProject = {
  id: "p_shop",
  name: "shop-app",
  policy,
  members: { [TOBI]: member(TOBI, "Tobi", "owner"), [ANA]: member(ANA, "Ana", "approver"), [SAM]: member(SAM, "Sam", "collaborator") },
  former: {},
  invites: [],
  hostRenamedTo: null,
};

/** Ana on Tobi's Mac; Sam too; Tobi at his own Mac. */
const ana: Viewer = { you: ANA, role: "approver", project: shop };
const sam: Viewer = { you: SAM, role: "collaborator", project: shop };
const tobi: Viewer = { you: null, role: "owner", project: shop };

function info(startedBy?: string): AgentInfo {
  return {
    id: "t1",
    parentId: null,
    rootId: "t1",
    projectId: "p_shop",
    kind: "thread",
    title: "Checkout",
    color: 0,
    options: { model: "m", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
    ...(startedBy && { startedBy }),
  };
}

type Line = AgentEvent | [AgentEvent, { by?: string; loop?: string }];

/** Thread t1, started by `startedBy` (absent: the host's own user), after `lines`. */
function thread(startedBy: string | undefined, ...lines: Line[]): AgentState {
  const envs: Envelope[] = [{ type: "spawned", agent: info(startedBy) } as AgentEvent, ...lines].map((line, i) => {
    const [event, who] = Array.isArray(line) ? line : [line, {}];
    return { seq: i + 1, agentId: "t1", at: i, event, ...who };
  });
  return applyEvents(initialAgentsState, envs).agents.t1;
}

const said = (turn: number, by?: string): Line => [{ type: "userMessage", turn, text: "go" }, { by }];
const asked = (to: string[]): AgentEvent => ({ type: "questionAsked", request: { id: "q1", questions: [], to } });

describe("viewerIn", () => {
  const runner = (over: Partial<RunnerSummary>): RunnerSummary => ({
    id: "local",
    name: "This computer",
    url: "",
    local: true,
    isDefault: true,
    state: "connected",
    kind: "own",
    ...over,
  });

  it("is nobody in particular where nothing is shared, and you or the owner where it is", () => {
    const thisMac = runner({ projects: [{ id: "p_mine", name: "mine" }] });
    const tobisMac = runner({ id: "r_1", local: false, kind: "shared", you: member(ANA, "Ana", "approver"), projects: [{ id: "p_shop", name: "shop" }] });
    const runners = [thisMac, tobisMac];
    expect(viewerIn("p_alone", runners, {})).toBeNull();
    expect(viewerIn("p_mine", runners, {})).toEqual({ you: null, role: "owner", project: undefined });
    expect(viewerIn("p_shop", runners, { p_shop: shop })).toEqual({ you: ANA, role: "approver", project: shop });
  });
});

describe("approval requests", () => {
  it("are for approvers and the owner, and for everyone where nothing is shared", () => {
    const sams = thread(SAM, said(1, SAM));
    expect(mayApprove(ana, sams)).toBe(true);
    expect(mayApprove(tobi, sams)).toBe(true);
    expect(mayApprove(sam, sams)).toBe(false);
    expect(mayApprove(null, sams)).toBe(true);
  });

  it("aren't an approver's to answer for their own turn, unless the project lets them", () => {
    const anas = thread(SAM, said(1, ANA));
    expect(mayApprove(ana, anas)).toBe(false);
    expect(mayApprove({ ...ana, project: { ...shop, policy: { ...policy, selfApprove: true } } }, anas)).toBe(true);
    // Her Muon running someone else's turn makes it hers too.
    const run = thread(SAM, said(1, SAM), [{ type: "textDelta", text: "ok" }, { loop: ANA }]);
    expect(mayApprove(ana, run)).toBe(false);
    // The owner answers for their own turns.
    expect(mayApprove(tobi, thread(undefined, said(1)))).toBe(true);
  });
});

describe("questions", () => {
  it("are for the people they're addressed to", () => {
    const t = thread(SAM);
    const request = { id: "q1", questions: [], to: [ANA] };
    expect(askedYou(ana, request, t)).toBe(true);
    expect(askedYou(sam, request, t)).toBe(false);
    expect(askedYou(tobi, request, t)).toBe(false);
    expect(askedYou(tobi, { ...request, to: [TOBI] }, t)).toBe(true);
  });

  it("addressed to nobody, are for whoever started the thread", () => {
    const request = { id: "q1", questions: [] };
    expect(askedYou(sam, request, thread(SAM))).toBe(true);
    expect(askedYou(ana, request, thread(SAM))).toBe(false);
    expect(askedYou(tobi, request, thread(undefined))).toBe(true);
    expect(askedYou(tobi, request, thread(TOBI))).toBe(true);
    expect(askedYou(ana, request, thread(undefined))).toBe(false);
  });
});

describe("reminders", () => {
  it("are for the person whose turn set them", () => {
    expect(remindsYou(ana, ANA)).toBe(true);
    expect(remindsYou(sam, ANA)).toBe(false);
    expect(remindsYou(tobi, TOBI)).toBe(true);
    expect(remindsYou(tobi, undefined)).toBe(true);
    expect(remindsYou(ana, undefined)).toBe(false);
    expect(remindsYou(null, ANA)).toBe(true);
  });
});

describe("finished threads", () => {
  it("are news to whoever started them and whoever wrote in them", () => {
    const t = thread(SAM, said(1, SAM), said(2, ANA));
    expect(involvesYou(sam, t)).toBe(true);
    expect(involvesYou(ana, t)).toBe(true);
    expect(involvesYou(tobi, t)).toBe(false);
    expect(involvesYou(tobi, thread(undefined, said(1)))).toBe(true);
    expect(involvesYou(null, t)).toBe(true);
  });
});

describe("waitsOnYou", () => {
  it("lists a thread for the people its question or prompt is for", () => {
    const question = thread(SAM, said(1, SAM), asked([ANA]));
    expect(waitsOnYou(ana, question, question)).toBe(true);
    expect(waitsOnYou(sam, question, question)).toBe(false);
    const prompt = thread(SAM, said(1, SAM), {
      type: "permissionRequested",
      request: { id: "p1", tool: "bash", title: "Run", detail: null, suggestedRule: null } as never,
    });
    expect(waitsOnYou(ana, prompt, prompt)).toBe(true);
    expect(waitsOnYou(sam, prompt, prompt)).toBe(false);
  });

  it("leaves adding an MCP server to admins", () => {
    const proposal = thread(SAM, said(1, SAM), { type: "mcpServerProposed", proposal: { id: "m1", name: "fetch" } as never });
    expect(waitsOnYou(ana, proposal, proposal)).toBe(false);
    expect(waitsOnYou({ ...ana, role: "admin" }, proposal, proposal)).toBe(true);
  });
});

describe("isNewsForYou", () => {
  it("tells each person only what's theirs", () => {
    const t = thread(SAM, said(1, SAM));
    const done: AgentEvent = { type: "status", status: "idle", activity: null };
    expect(isNewsForYou(sam, done, t, t)).toBe(true);
    expect(isNewsForYou(ana, done, t, t)).toBe(false);
    expect(isNewsForYou(ana, asked([ANA]), t, t)).toBe(true);
    expect(isNewsForYou(sam, asked([ANA]), t, t)).toBe(false);
    const withReminder = thread(SAM, { type: "reminderSet", reminder: { id: "r1", message: "Hi", trigger: [], state: "waiting", setBy: SAM } });
    const fired: AgentEvent = { type: "reminderFired", reminderId: "r1", message: "Hi", reason: "18:10" };
    expect(isNewsForYou(sam, fired, withReminder, withReminder)).toBe(true);
    expect(isNewsForYou(ana, fired, withReminder, withReminder)).toBe(false);
    expect(isNewsForYou(ana, { type: "scheduleProposed", proposal: {} as never }, t, t)).toBe(true);
    expect(isNewsForYou(sam, { type: "scheduleProposed", proposal: {} as never }, t, t)).toBe(false);
  });
});
