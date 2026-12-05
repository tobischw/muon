// Reducer cost while a long thread streams. Skipped in `pnpm test`; run it with
// `MUON_BENCH=1 pnpm exec vitest run src/store/agents.perf.test.ts --silent=false`.
import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvent, applyEvents, initialAgentsState, selectWorktreeVersion, type AgentsState } from "./agents";

const ITEMS = 5_000;
const RUNS = 20_000;

function info(id: string, parentId: string | null = null): AgentInfo {
  return {
    id,
    parentId,
    rootId: "t1",
    projectId: "p1",
    kind: parentId ? "subagent" : "thread",
    title: id,
    color: 0,
    options: { model: "claude-opus-5-5", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

/** A thread with `ITEMS` transcript items, ending in streamed text, plus a subagent with a quarter as many. */
function longThread(): AgentsState {
  const events: [string, AgentEvent][] = [
    ["t1", { type: "spawned", agent: info("t1") }],
    ["s1", { type: "spawned", agent: info("s1", "t1") }],
  ];
  // Each round adds two items: a tool call and the text after it.
  for (let i = 0; i < (ITEMS / 2) * 1.25; i++) {
    const agent = i % 5 === 0 ? "s1" : "t1";
    const id = `c${i}`;
    events.push([agent, { type: "toolStarted", call: { id, name: "read_file", title: "Read a.ts", detail: null, childAgentId: null } }]);
    events.push([agent, { type: "toolFinished", result: { callId: id, ok: true, summary: "3 lines", output: "x", patch: null, images: [] } }]);
    events.push([agent, { type: "textDelta", text: "Looked at it. " }]);
  }
  events.push(["t1", { type: "textDelta", text: "Now" }]);
  return applyEvents(initialAgentsState, events.map(([agentId, event], i) => ({ seq: i + 1, agentId, at: i, event })));
}

/** Mean microseconds per run, after a warm-up. */
function measure(run: () => void): number {
  for (let i = 0; i < RUNS / 10; i++) run();
  const start = performance.now();
  for (let i = 0; i < RUNS; i++) run();
  return ((performance.now() - start) * 1000) / RUNS;
}

// `process` isn't in the app's types; vitest runs on Node.
const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};

describe.skipIf(!env.MUON_BENCH)(`streaming into a ${ITEMS}-item thread`, () => {
  it("measures a text delta and the worktree selector", () => {
    let state = longThread();
    const delta = (): Envelope => ({ seq: state.lastSeq + 1, agentId: "t1", at: 0, event: { type: "textDelta", text: "." } });
    const items = state.agents.t1.transcript.length;
    expect(items).toBeGreaterThanOrEqual(ITEMS);

    const apply = measure(() => (state = applyEvent(state, delta())));
    // Each panel showing the thread's files runs the selector on every store update.
    const applyAndSelect = measure(() => {
      state = applyEvent(state, delta());
      for (let panel = 0; panel < 4; panel++) selectWorktreeVersion(state, "t1");
    });
    const selectUnchanged = measure(() => selectWorktreeVersion(state, "t1"));

    console.log(
      [
        `thread items: ${items}, subagent items: ${state.agents.s1.transcript.length}`,
        `apply a text delta: ${apply.toFixed(2)} µs`,
        `apply a delta + 4 selectWorktreeVersion calls: ${applyAndSelect.toFixed(2)} µs`,
        `selectWorktreeVersion, store unchanged: ${selectUnchanged.toFixed(2)} µs`,
      ].join("\n"),
    );
  });
});
