// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentInfo, Envelope, Snapshot } from "@/lib/protocol";
import type { AgentsState } from "./agents";

let deliver: (env: Envelope) => void = () => {};
let resolveSnapshot: (snapshot: Snapshot) => void = () => {};

vi.mock("@/lib/api", () => ({
  onAgentEvent: (handler: (env: Envelope) => void) => {
    deliver = handler;
    return Promise.resolve(() => {});
  },
  api: {
    snapshot: () => new Promise<Snapshot>((resolve) => (resolveSnapshot = resolve)),
  },
}));

const { startSync } = await import("./sync");
const { useAgents } = await import("./agents-store");
const { initialAgentsState } = await import("./agents");

const info: AgentInfo = {
  id: "t1",
  parentId: null,
  rootId: "t1",
  projectId: "p1",
  kind: "thread",
  title: "t1",
  color: 0,
  options: { model: "claude-opus-5-5", effort: "high", mode: "autoEdit" },
  cwd: "/tmp",
  branch: null,
  forkedFrom: null,
  createdAt: 0,
};

const delta = (seq: number, text: string): Envelope => ({ seq, agentId: "t1", at: seq, event: { type: "textDelta", text } });

describe("startSync", () => {
  // Live events wait for the next frame, or the hidden-window timer; both are faked here.
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame"] });
    useAgents.setState(initialAgentsState);
  });
  afterEach(() => vi.useRealTimers());

  it("doesn't apply a live delta twice when the snapshot merged it into an earlier event", async () => {
    const onLive = vi.fn();
    const started = startSync(onLive);
    await Promise.resolve();

    // Streaming while the UI reloads: seq 3 arrives live and is buffered…
    deliver(delta(3, "lo"));
    // …and the engine's history already merged it into the delta at seq 2.
    resolveSnapshot({
      events: [{ seq: 1, agentId: "t1", at: 0, event: { type: "spawned", agent: info } }, delta(2, "Hello")],
      lastSeq: 3,
    });
    await started;
    deliver(delta(4, "!"));
    vi.runAllTimers();

    const transcript = useAgents.getState().agents.t1.transcript;
    expect(transcript).toHaveLength(1);
    expect(transcript[0]).toMatchObject({ kind: "text", text: "Hello!" });
    expect(onLive.mock.calls.map(([env]) => (env as Envelope).seq)).toEqual([4]);
  });

  it("applies a burst of live events in one store update, telling listeners about each", async () => {
    const textOf = (state: AgentsState) => state.agents.t1.transcript.flatMap((i) => (i.kind === "text" ? [i.text] : [])).join("");
    const before: string[] = [];
    const started = startSync((_env, state) => before.push(textOf(state)));
    await Promise.resolve();
    resolveSnapshot({ events: [{ seq: 1, agentId: "t1", at: 0, event: { type: "spawned", agent: info } }], lastSeq: 1 });
    await started;
    const sets = vi.fn();
    const unsubscribe = useAgents.subscribe(sets);

    for (let seq = 2; seq < 202; seq++) deliver(delta(seq, "."));
    expect(sets).not.toHaveBeenCalled();
    vi.advanceTimersToNextFrame();
    unsubscribe();

    expect(sets).toHaveBeenCalledTimes(1);
    expect(textOf(useAgents.getState())).toHaveLength(200);
    expect(before).toHaveLength(200);
    expect(before.slice(0, 3)).toEqual(["", ".", ".."]);
  });
});
