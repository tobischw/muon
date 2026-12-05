// @vitest-environment jsdom
// Streaming into a long transcript re-renders only what changed: earlier messages keep their
// rendered Markdown, and of the reply being written only its last block is parsed again.
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

const counts = vi.hoisted(() => ({ markdown: 0, tool: 0, user: 0 }));

vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => new Promise(() => {})), convertFileSrc: (p: string) => p }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock("react-markdown", async (importOriginal) => {
  const { default: ReactMarkdown } = await importOriginal<typeof import("react-markdown")>();
  return {
    default: (props: Parameters<typeof ReactMarkdown>[0]) => {
      counts.markdown++;
      return ReactMarkdown(props);
    },
  };
});
vi.mock("./items/ToolRow", async (importOriginal) => {
  const { ToolRow } = await importOriginal<typeof import("./items/ToolRow")>();
  return {
    ToolRow: (props: Parameters<typeof ToolRow>[0]) => {
      counts.tool++;
      return ToolRow(props);
    },
  };
});
vi.mock("./items/UserMessage", async (importOriginal) => {
  const { UserMessage } = await importOriginal<typeof import("./items/UserMessage")>();
  return {
    UserMessage: (props: Parameters<typeof UserMessage>[0]) => {
      counts.user++;
      return UserMessage(props);
    },
  };
});

const { applyEvent } = await import("@/store/agents");
const { useAgents } = await import("@/store/agents-store");
const { useTidy } = await import("./tidy/store");
const { TranscriptAgentContext } = await import("./transcript-agent");
const { Transcript } = await import("./Transcript");
const { FIXTURE_AGENT, nextDelta, streamingThread } = await import("./transcript-fixture");

beforeAll(() => {
  // jsdom has no layout engine.
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  window.matchMedia ??= () => ({ matches: false }) as MediaQueryList;
});

afterEach(cleanup);

function view() {
  const agent = useAgents.getState().agents[FIXTURE_AGENT];
  return (
    <TranscriptAgentContext value={FIXTURE_AGENT}>
      <Transcript agent={agent} />
    </TranscriptAgentContext>
  );
}

describe("Transcript while streaming", () => {
  it("re-renders only the reply being written in a 100-message transcript", () => {
    // 33 finished turns of four items each, then the streaming turn: a little over 100 items.
    useAgents.setState(streamingThread(33));
    expect(useAgents.getState().agents[FIXTURE_AGENT].transcript.length).toBeGreaterThanOrEqual(100);
    const { rerender } = render(view());
    // Each reply parses block by block: six top-level blocks each.
    expect(counts.markdown).toBe(34 * 6);

    counts.markdown = counts.tool = counts.user = 0;
    act(() => useAgents.setState((s) => applyEvent(s, nextDelta(s))));
    rerender(view());

    expect(counts).toEqual({ markdown: 1, tool: 0, user: 0 });
  });

  it("leaves the steps inside an opened fold alone", () => {
    // The agent folds the first turn's tool call; the user opens the fold.
    const thread = streamingThread(33);
    const fold = { seq: thread.lastSeq + 1, agentId: FIXTURE_AGENT, at: 0, event: { type: "stepsCollapsed", fromCallId: "call1", toCallId: "call1", summary: "Read the parser" } } as const;
    useAgents.setState(applyEvent(thread, fold));
    const toolKey = useAgents.getState().agents[FIXTURE_AGENT].transcript.find((i) => i.kind === "tool")!.key;
    useTidy.getState().setOpen(FIXTURE_AGENT, `steps:${toolKey}`, true);
    const { rerender, container } = render(view());
    expect(container.textContent).toContain("Read the parser");

    counts.markdown = counts.tool = counts.user = 0;
    act(() => useAgents.setState((s) => applyEvent(s, nextDelta(s))));
    rerender(view());

    expect(counts).toEqual({ markdown: 1, tool: 0, user: 0 });
  });
});

// Wall time per streamed delta in jsdom. Skipped in `pnpm test`; run it with
// `MUON_BENCH=1 pnpm exec vitest run src/features/chat/Transcript.render.test.tsx --silent=false`.
const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};

describe.skipIf(!env.MUON_BENCH)("Transcript streaming cost", () => {
  it.each([20, 60, 120])("measures a delta with %i earlier replies", (turns) => {
    useAgents.setState(streamingThread(turns));
    const { rerender } = render(view());
    const delta = () => {
      act(() => useAgents.setState((s) => applyEvent(s, nextDelta(s))));
      rerender(view());
    };
    for (let i = 0; i < 5; i++) delta();
    const runs = 30;
    const start = performance.now();
    for (let i = 0; i < runs; i++) delta();
    console.log(`${turns} earlier replies: ${((performance.now() - start) / runs).toFixed(2)} ms per delta`);
  });
});
