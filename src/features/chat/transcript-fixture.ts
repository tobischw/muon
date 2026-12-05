// A long finished thread with a reply streaming at its end, for render tests and benchmarks.
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type AgentsState } from "@/store/agents";

export const FIXTURE_AGENT = "t1";

/** About 1.5 KB of the Markdown agents write: headings, lists, inline code, a fenced block, a table. */
export const SAMPLE_REPLY = [
  "## What changed",
  "",
  "I moved the parser into `src/lib/parse.ts` and kept the old entry point as a thin wrapper, so",
  "callers don't change. The tokenizer now walks the input once instead of twice.",
  "",
  "- **Tokenizer**: one pass, with a lookahead of one character",
  "- **Errors**: carry the line and column, shown as `file:line:col`",
  "- **Tests**: added cases for empty input, unicode and very long lines",
  "",
  "```ts",
  "export function parse(input: string): Node[] {",
  "  const tokens = tokenize(input);",
  "  return tokens.map(toNode);",
  "}",
  "```",
  "",
  "| Case | Before | After |",
  "| --- | --- | --- |",
  "| 10 KB | 4.1 ms | 1.9 ms |",
  "| 1 MB | 410 ms | 180 ms |",
  "",
  "One thing to check: the old wrapper logged a warning on trailing whitespace. I kept that, but it",
  "might be worth dropping, since nothing reads those logs. See https://example.com/notes for the",
  "discussion that led to it.",
  "",
  "Next I'd look at the formatter, which still walks the tree twice.",
].join("\n");

function info(): AgentInfo {
  return {
    id: FIXTURE_AGENT,
    parentId: null,
    rootId: FIXTURE_AGENT,
    projectId: "p1",
    kind: "thread",
    title: "Parser",
    color: 0,
    options: { model: "claude-opus-5-5", effort: "high", mode: "autoEdit" },
    cwd: "/tmp",
    branch: null,
    forkedFrom: null,
    createdAt: 0,
  };
}

/**
 * `turns` finished turns (a message, a tool call and a reply each), then a turn whose reply is
 * streaming. Four items per finished turn, counting the turn's end.
 */
export function streamingThread(turns: number): AgentsState {
  const events: AgentEvent[] = [{ type: "spawned", agent: info() }];
  const turn = (n: number, done: boolean) => {
    const id = `call${n}`;
    events.push(
      { type: "userMessage", turn: n, text: `Question ${n}: can you tidy the parser?` },
      { type: "status", status: "working", activity: null },
      { type: "toolStarted", call: { id, name: "read_file", title: "Read src/lib/parse.ts", detail: null, childAgentId: null } },
      { type: "toolFinished", result: { callId: id, ok: true, summary: "120 lines", output: "", patch: null, images: [] } },
      { type: "textDelta", text: SAMPLE_REPLY },
    );
    if (done) events.push({ type: "status", status: "idle", activity: null });
  };
  for (let n = 1; n <= turns; n++) turn(n, true);
  turn(turns + 1, false);
  return applyEvents(initialAgentsState, events.map((event, i): Envelope => ({ seq: i + 1, agentId: FIXTURE_AGENT, at: i, event })));
}

/** The next streamed piece of the reply at the end. */
export function nextDelta(state: AgentsState, text = " more"): Envelope {
  return { seq: state.lastSeq + 1, agentId: FIXTURE_AGENT, at: state.lastSeq + 1, event: { type: "textDelta", text } };
}
