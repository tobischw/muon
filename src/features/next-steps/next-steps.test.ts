import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, CommandContribution, Envelope, MergeState, ProcessInfo } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentState } from "@/store/agents";
import { MAX_STEPS, nextSteps, pickEffect, type NextStep, type StepFacts } from "./next-steps";

function info(kind: AgentInfo["kind"] = "thread"): AgentInfo {
  return {
    id: "t1",
    parentId: kind === "subagent" ? "t0" : null,
    rootId: kind === "subagent" ? "t0" : "t1",
    projectId: "p1",
    kind,
    title: "Fix the parser",
    color: 0,
    options: { model: "claude-opus-5-5", effort: "high", mode: "fullAuto" },
    cwd: "/tmp",
    branch: "muon/t1",
    forkedFrom: null,
    createdAt: 0,
  };
}

const merge = (over: Partial<MergeState> = {}): MergeState => ({
  target: "main",
  head: "abc",
  ahead: 2,
  behind: 0,
  uncommitted: false,
  conflicts: 0,
  ...over,
});

const suggested = (over: Partial<Extract<AgentEvent, { type: "nextStepsSuggested" }>> = {}): AgentEvent => ({
  type: "nextStepsSuggested",
  turn: 1,
  prompts: ["Add tests for the parser", "Deploy to staging"],
  ...over,
});

const tool = (id: string, name: string, detail: string | null, path?: string): AgentEvent[] => [
  { type: "toolStarted", call: { id, name, title: name, detail, childAgentId: null } },
  {
    type: "toolFinished",
    result: { callId: id, ok: true, summary: "", output: "", patch: path ? { path, before: "", after: "x" } : null, images: [] },
  } as AgentEvent,
];

const working: AgentEvent = { type: "status", status: "working", activity: null };
const idle: AgentEvent = { type: "status", status: "idle", activity: null };

/** A thread that ran turn 1 (`during` happening in it), went idle, then got `after`. */
function thread(during: AgentEvent[] = [], after: AgentEvent[] = [], kind: AgentInfo["kind"] = "thread"): AgentState {
  const events: AgentEvent[] = [
    { type: "spawned", agent: info(kind) },
    working,
    { type: "userMessage", turn: 1, text: "Fix the parser" },
    ...during,
    { type: "textDelta", text: "The parser handles nested lists now." },
    idle,
    ...after,
  ];
  const envelopes: Envelope[] = events.map((event, i) => ({ seq: i + 1, agentId: "t1", at: 1000 + i, event }));
  return applyEvents(initialAgentsState, envelopes).agents.t1;
}

const facts = (over: Partial<StepFacts> = {}): StepFacts => ({
  draft: "",
  cleared: undefined,
  mergeBarReviews: false,
  processes: [],
  openPr: null,
  suggest: true,
  ...over,
});

const labels = (steps: NextStep[]) => steps.map((s) => s.label);

const server = (over: Partial<ProcessInfo> = {}): ProcessInfo => ({
  id: "proc1",
  agentId: "t1",
  threadId: "t1",
  callId: "c1",
  command: "pnpm dev",
  cwd: "/tmp",
  background: true,
  pid: 1,
  startedAt: 1003,
  endedAt: null,
  status: { state: "running" },
  ports: [5173],
  ...over,
});

const openPr = { id: "muon.pr-helper.openPr", extensionId: "muon.pr-helper", title: "Open PR", category: "PR helper", icon: null } as CommandContribution;

describe("when the row shows", () => {
  it("offers the suggestions once a thread's turn has finished and it waits for the user", () => {
    expect(labels(nextSteps(thread([], [suggested()]), facts()))).toEqual(["Add tests for the parser", "Deploy to staging"]);
  });

  it("shows nothing while the thread works or waits on a question or an approval", () => {
    expect(nextSteps(thread([], [suggested(), working]), facts())).toEqual([]);
    const asked: AgentEvent = { type: "questionAsked", request: { id: "q1", questions: [] } } as unknown as AgentEvent;
    expect(nextSteps(thread([], [suggested(), asked]), facts())).toEqual([]);
    const waiting: AgentEvent = { type: "status", status: "waiting", activity: null };
    expect(nextSteps(thread([], [suggested(), waiting]), facts())).toEqual([]);
  });

  it("shows nothing for subagents", () => {
    expect(nextSteps(thread([], [suggested(), { type: "mergeChecked", state: merge() }], "subagent"), facts())).toEqual([]);
  });

  it("ignores suggestions for an earlier turn", () => {
    expect(nextSteps(thread([], [suggested({ turn: 0 })]), facts())).toEqual([]);
  });

  it("goes away as soon as the user types or sends, and once they picked a step", () => {
    const agent = thread([], [suggested()]);
    expect(nextSteps(agent, facts({ draft: "And" }))).toEqual([]);
    expect(nextSteps(agent, facts({ draft: "  " }))).toHaveLength(2);
    expect(nextSteps(agent, facts({ cleared: 1 }))).toEqual([]);
    const sent: AgentEvent = { type: "userMessage", turn: 2, text: "Add tests for the parser" };
    expect(nextSteps(thread([], [suggested(), working, sent]), facts())).toEqual([]);
  });
});

describe("app actions", () => {
  it("offers Review changes for unmerged work unless the merge bar already does", () => {
    const agent = thread([], [{ type: "mergeChecked", state: merge({ ahead: 0, uncommitted: true }) }]);
    expect(labels(nextSteps(agent, facts()))).toEqual(["Review changes"]);
    expect(nextSteps(agent, facts({ mergeBarReviews: true }))).toEqual([]);
    expect(nextSteps(thread([], [{ type: "mergeChecked", state: merge({ ahead: 0 }) }]), facts())).toEqual([]);
  });

  it("offers a preview of a server this turn started", () => {
    const steps = nextSteps(thread(), facts({ processes: [server()] }));
    expect(steps).toEqual([{ kind: "preview", label: "Open preview", port: 5173 }]);
    // Started before this turn, stopped, or one of the user's terminals: no.
    expect(nextSteps(thread(), facts({ processes: [server({ startedAt: 10 })] }))).toEqual([]);
    expect(nextSteps(thread(), facts({ processes: [server({ status: { state: "killed" } })] }))).toEqual([]);
    expect(nextSteps(thread(), facts({ processes: [server({ terminal: true })] }))).toEqual([]);
  });

  it("offers Open PR while the PR helper is on and the branch is ahead", () => {
    expect(labels(nextSteps(thread([], [{ type: "mergeChecked", state: merge() }]), facts({ openPr, mergeBarReviews: true })))).toEqual(["Open PR"]);
    expect(nextSteps(thread([], [{ type: "mergeChecked", state: merge({ ahead: 0 }) }]), facts({ openPr }))).toEqual([]);
    expect(nextSteps(thread([], [{ type: "mergeChecked", state: merge() }]), facts({ mergeBarReviews: true }))).toEqual([]);
  });

  it("offers Run tests, as a request, after edits that weren't tested", () => {
    const tested = suggested({ prompts: [], testCommand: "pnpm test" });
    const edited = tool("w1", "write_file", null, "src/parser.ts");
    expect(nextSteps(thread(edited, [tested]), facts())).toEqual([
      { kind: "prompt", label: "Run tests", text: "Run the tests with `pnpm test` and fix anything that fails." },
    ]);
    // Ran them, changed only an artifact, or no test command: no.
    expect(nextSteps(thread([...edited, ...tool("b1", "bash", "pnpm test")], [tested]), facts())).toEqual([]);
    expect(nextSteps(thread([...edited, ...tool("b1", "bash", "cargo test -p core")], [tested]), facts())).toEqual([]);
    expect(nextSteps(thread(tool("w1", "write_file", null, "artifact:plan.md"), [tested]), facts())).toEqual([]);
    expect(nextSteps(thread(edited, [suggested({ prompts: [] })]), facts())).toEqual([]);
  });

  it("offers only app actions with suggestions turned off", () => {
    const agent = thread([], [suggested(), { type: "mergeChecked", state: merge() }]);
    expect(labels(nextSteps(agent, facts({ suggest: false })))).toEqual(["Review changes"]);
  });
});

describe("the row", () => {
  it("holds at most three steps, a live preview and the changes first", () => {
    const agent = thread([], [suggested(), { type: "mergeChecked", state: merge() }]);
    const steps = nextSteps(agent, facts({ processes: [server()], openPr }));
    expect(steps).toHaveLength(MAX_STEPS);
    expect(labels(steps)).toEqual(["Open preview", "Review changes", "Add tests for the parser"]);
  });
});

describe("picking a step", () => {
  const request: NextStep = { kind: "prompt", label: "Add tests for the parser", text: "Add tests for the parser" };

  it("puts a request in the composer, or sends it with ⌘", () => {
    expect(pickEffect(request, false)).toEqual({ kind: "fill", text: "Add tests for the parser" });
    expect(pickEffect(request, true)).toEqual({ kind: "send", text: "Add tests for the parser" });
  });

  it("runs an app action either way", () => {
    expect(pickEffect({ kind: "review", label: "Review changes" }, false)).toEqual({ kind: "run" });
    expect(pickEffect({ kind: "preview", label: "Open preview", port: 5173 }, true)).toEqual({ kind: "run" });
  });
});
