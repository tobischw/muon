import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope } from "@/lib/protocol";
import {
  activeDuration,
  applyEvents,
  finishedTurn,
  initialAgentsState,
  isDone,
  latestCheckpointTurn,
  selectActiveThreads,
  selectDoneThreads,
  selectIsFocusFile,
  selectNeedsYou,
  selectRunningCount,
  selectThreads,
  selectTree,
  selectWorktreeVersion,
} from "./agents";

function info(id: string, parentId: string | null = null): AgentInfo {
  return {
    id,
    parentId,
    rootId: parentId ? "t1" : id,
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

function stream(...events: [string, number, AgentEvent][]): Envelope[] {
  return events.map(([agentId, at, event], i) => ({ seq: i + 1, agentId, at, event }));
}

describe("applyEvent", () => {
  it("merges consecutive text deltas and splits around tool calls", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "textDelta", text: "Hel" }],
        ["t1", 2, { type: "textDelta", text: "lo" }],
        ["t1", 3, { type: "toolStarted", call: { id: "c1", name: "read_file", title: "Read a.ts", detail: null, childAgentId: null } }],
        ["t1", 4, { type: "toolFinished", result: { callId: "c1", ok: true, summary: "3 lines", output: "x", patch: null, images: [] } }],
        ["t1", 5, { type: "textDelta", text: "Done" }],
      ),
    );
    const items = state.agents.t1.transcript;
    expect(items.map((i) => i.kind)).toEqual(["text", "tool", "text"]);
    expect(items[0]).toMatchObject({ text: "Hello" });
    expect(items[1]).toMatchObject({ result: { summary: "3 lines" } });
  });

  it("shows an approvals notice as a notice that links to the approvals", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "notice", message: "Retrying" }],
        ["t1", 2, { type: "approvalsPending", message: "Waiting for your approval" }],
      ),
    );
    const [plain, approvals] = state.agents.t1.transcript;
    expect(plain).toMatchObject({ kind: "notice", message: "Retrying" });
    expect(plain).not.toHaveProperty("approvals");
    expect(approvals).toMatchObject({ kind: "notice", message: "Waiting for your approval", approvals: true });
  });

  it("records conversations about a file, and discards as worktree changes", () => {
    const focused = applyEvents(
      initialAgentsState,
      stream(["t1", 0, { type: "spawned", agent: info("t1") }], ["t1", 1, { type: "fileFocused", path: "src/a.ts" }]),
    );
    expect(focused.agents.t1.transcript).toMatchObject([{ kind: "focus", path: "src/a.ts" }]);
    expect(selectIsFocusFile(focused, "t1", "src/a.ts")).toBe(true);
    expect(selectIsFocusFile(focused, "t1", "src/b.ts")).toBe(false);

    const discarded = applyEvents(focused, [{ seq: 3, agentId: "t1", at: 2, event: { type: "fileDiscarded", path: "src/a.ts" } }]);
    expect(discarded.agents.t1.transcript.at(-1)).toMatchObject({ kind: "discarded", path: "src/a.ts" });
    expect(selectWorktreeVersion(discarded, "t1")).toBe(selectWorktreeVersion(focused, "t1") + 1);
  });

  it("tracks active time across stretches", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 100, { type: "status", status: "thinking", activity: null }],
        ["t1", 300, { type: "status", status: "working", activity: "Reading" }],
        ["t1", 600, { type: "status", status: "idle", activity: null }],
        ["t1", 1000, { type: "status", status: "thinking", activity: null }],
      ),
    );
    const agent = state.agents.t1;
    expect(agent.activeMs).toBe(500);
    expect(agent.endedAt).toBe(600);
    expect(activeDuration(agent, 1200)).toBe(700);
  });

  it("links children and finishes subagents with their outcome", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["s1", 1, { type: "spawned", agent: info("s1", "t1") }],
        ["s1", 2, { type: "status", status: "working", activity: "Searching" }],
        ["s1", 5, { type: "finished", outcome: { kind: "done", summary: "found it" } }],
      ),
    );
    expect(state.agents.t1.children).toEqual(["s1"]);
    expect(state.agents.s1.status).toBe("done");
    expect(state.agents.s1.activeMs).toBe(3);
    expect(selectTree(state.agents, "t1").map((n) => [n.agent.info.id, n.depth])).toEqual([
      ["t1", 0],
      ["s1", 1],
    ]);
    expect(selectThreads(state, "p1").map((a) => a.info.id)).toEqual(["t1"]);
  });

  it("clears a subagent's outcome when it's resumed, keeping the earlier one in its transcript", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["s1", 1, { type: "spawned", agent: info("s1", "t1") }],
        ["s1", 1, { type: "userMessage", turn: 1, text: "Find it" }],
        ["s1", 2, { type: "status", status: "working", activity: null }],
        ["s1", 5, { type: "finished", outcome: { kind: "done", summary: "found it" } }],
        ["s1", 8, { type: "userMessage", turn: 2, text: "Now fix it" }],
        ["s1", 8, { type: "status", status: "working", activity: null }],
      ),
    );
    const s1 = state.agents.s1;
    expect(s1).toMatchObject({ outcome: null, status: "working", turn: 2, activeSince: 8 });
    expect(s1.transcript.map((i) => i.kind)).toEqual(["user", "outcome", "user"]);

    const finished = applyEvents(state, [
      { seq: 8, agentId: "s1", at: 10, event: { type: "finished", outcome: { kind: "done", summary: "fixed" } } },
    ]);
    expect(finished.agents.s1).toMatchObject({ status: "done", outcome: { summary: "fixed" }, activeMs: 5 });
  });

  it("records and resolves permission requests", () => {
    const request = { id: "r1", tool: "bash", title: "Run pnpm test", detail: null, suggestedRule: "pnpm test *" };
    const asked = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "status", status: "waiting", activity: "Run pnpm test" }],
        ["t1", 1, { type: "permissionRequested", request }],
      ),
    );
    expect(asked.agents.t1.pendingPermission?.id).toBe("r1");
    expect(selectNeedsYou(asked, "p1")).toHaveLength(1);

    const resolved = applyEvents(asked, [
      { seq: 4, agentId: "t1", at: 2, event: { type: "permissionResolved", requestId: "r1", decision: "allowOnce" } },
    ]);
    expect(resolved.agents.t1.pendingPermission).toBeNull();
    expect(resolved.agents.t1.transcript.at(-1)).toMatchObject({ kind: "permission", decision: "allowOnce" });
  });

  const questions = {
    id: "q1",
    questions: [
      {
        question: "Which database?",
        header: "Database",
        options: [
          { label: "Postgres (recommended)", description: "Robust" },
          { label: "SQLite", description: null },
        ],
        multiSelect: false,
      },
    ],
  };

  function askQuestions() {
    return applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "questionAsked", request: questions }],
        ["t1", 1, { type: "status", status: "waiting", activity: "Asks: Which database?" }],
      ),
    );
  }

  it("records questions as pending until answered", () => {
    const asked = askQuestions();
    expect(asked.agents.t1.pendingQuestion?.id).toBe("q1");
    expect(asked.agents.t1.transcript.at(-1)).toMatchObject({ kind: "question", state: "pending", answers: null });
    expect(selectNeedsYou(asked, "p1")).toHaveLength(1);

    const answers = [{ question: "Which database?", selected: ["SQLite"], other: null }];
    const answered = applyEvents(asked, [
      { seq: 4, agentId: "t1", at: 2, event: { type: "questionAnswered", requestId: "q1", answers } },
      { seq: 5, agentId: "t1", at: 2, event: { type: "status", status: "working", activity: null } },
    ]);
    expect(answered.agents.t1.pendingQuestion).toBeNull();
    expect(answered.agents.t1.transcript.at(-1)).toMatchObject({ kind: "question", state: "answered", answers });
    expect(selectNeedsYou(answered, "p1")).toHaveLength(0);
  });

  it("marks skipped questions", () => {
    const skipped = applyEvents(askQuestions(), [
      { seq: 4, agentId: "t1", at: 2, event: { type: "questionAnswered", requestId: "q1", answers: null } },
    ]);
    expect(skipped.agents.t1.pendingQuestion).toBeNull();
    expect(skipped.agents.t1.transcript.at(-1)).toMatchObject({ kind: "question", state: "skipped", answers: null });
  });

  it("keeps the pending question when another request is answered", () => {
    const other = applyEvents(askQuestions(), [
      { seq: 4, agentId: "t1", at: 2, event: { type: "questionAnswered", requestId: "q0", answers: null } },
    ]);
    expect(other.agents.t1.pendingQuestion?.id).toBe("q1");
    expect(other.agents.t1.transcript.at(-1)).toMatchObject({ state: "pending" });
  });

  it("records compaction as a transcript item between turns", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "textDelta", text: "Before" }],
        ["t1", 2, { type: "compacted", summary: "Read the repo; fixing tests." }],
        ["t1", 3, { type: "compacted", summary: null }],
        ["t1", 4, { type: "textDelta", text: "After" }],
      ),
    );
    const items = state.agents.t1.transcript;
    expect(items.map((i) => i.kind)).toEqual(["text", "compacted", "compacted", "text"]);
    expect(items[1]).toMatchObject({ summary: "Read the repo; fixing tests.", key: "3", at: 2 });
    expect(items[2]).toMatchObject({ summary: null });
  });

  it("keeps why and how much a compaction saved", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "compacted", summary: null, reason: "idle", clearedOutputs: 14, savedTokens: 38_000 }],
      ),
    );
    expect(state.agents.t1.transcript[0]).toMatchObject({ kind: "compacted", reason: "idle", clearedOutputs: 14, savedTokens: 38_000 });
    expect(state.agents.t1.transcript[0]).not.toHaveProperty("type");
  });

  it("keeps the latest context usage", () => {
    const usage = (promptTokens: number) => ({
      model: "anthropic:claude-opus-5-5",
      promptTokens,
      cachedTokens: 0,
      turnOutputTokens: 0,
      contextWindow: 200_000,
      maxOutputTokens: 32_000,
      compactAt: 150_000,
    });
    const spawned = applyEvents(initialAgentsState, stream(["t1", 0, { type: "spawned", agent: info("t1") }]));
    expect(spawned.agents.t1.context).toBeNull();
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "contextUsed", context: usage(10_000) }],
        ["t1", 2, { type: "contextUsed", context: usage(84_000) }],
      ),
    );
    expect(state.agents.t1.context?.promptTokens).toBe(84_000);
    expect(state.agents.t1.transcript).toEqual([]);
  });

  it("ignores duplicate or out-of-order sequence numbers", () => {
    const events = stream(
      ["t1", 0, { type: "spawned", agent: info("t1") }],
      ["t1", 1, { type: "checkpoint", turn: 1, sha: "abc" }],
    );
    const once = applyEvents(initialAgentsState, events);
    const twice = applyEvents(once, events);
    expect(twice).toBe(once);
    expect(latestCheckpointTurn(twice.agents.t1)).toBe(1);
  });
});

describe("pinning", () => {
  const pinned = (pinned: boolean): AgentEvent => ({ type: "pinned", pinned });

  it("tracks the pinned flag and keeps pinned threads on top", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t2", 0, { type: "spawned", agent: { ...info("t2"), createdAt: 1 } }],
        ["t3", 0, { type: "spawned", agent: { ...info("t3"), createdAt: 2 } }],
        ["t1", 3, pinned(true)],
      ),
    );
    expect(state.agents.t1.pinned).toBe(true);
    expect(selectActiveThreads(state, "p1").map((a) => a.info.id)).toEqual(["t1", "t3", "t2"]);

    const unpinned = applyEvents(state, [{ seq: 5, agentId: "t1", at: 4, event: pinned(false) }]);
    expect(unpinned.agents.t1.pinned).toBe(false);
    expect(selectActiveThreads(unpinned, "p1").map((a) => a.info.id)).toEqual(["t3", "t2", "t1"]);
  });
});

describe("titles", () => {
  it("replaces the title when a thread is retitled, keeping everything else", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: { ...info("t1"), title: "Can you make the mermaid diagrams…" } }],
        ["t1", 1, { type: "retitled", title: "Mermaid theme for dark mode", automatic: true }],
      ),
    );
    expect(state.agents.t1.info.title).toBe("Mermaid theme for dark mode");
    expect(state.agents.t1.info.options.model).toBe("claude-opus-5-5");
    const renamed = applyEvents(state, [{ seq: 3, agentId: "t1", at: 2, event: { type: "retitled", title: "Diagrams", automatic: false } }]);
    expect(renamed.agents.t1.info.title).toBe("Diagrams");
  });
});

describe("archiving", () => {
  const archived = (archived: boolean, automatic = false): AgentEvent => ({ type: "archived", archived, automatic });

  it("tracks the archived flag, when and how it was set", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 10, archived(true, true)],
      ),
    );
    expect(state.agents.t1).toMatchObject({ archived: true, archivedAt: 10, archivedAutomatically: true });

    const reopened = applyEvents(state, [{ seq: 3, agentId: "t1", at: 20, event: archived(false) }]);
    expect(reopened.agents.t1).toMatchObject({ archived: false, archivedAt: null, archivedAutomatically: false });
  });

  it("splits a project's threads into active and done, most recently archived first", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t2", 0, { type: "spawned", agent: { ...info("t2"), createdAt: 1 } }],
        ["t3", 0, { type: "spawned", agent: { ...info("t3"), createdAt: 2 } }],
        ["t1", 5, archived(true)],
        ["t2", 9, archived(true, true)],
      ),
    );
    expect(selectActiveThreads(state, "p1").map((a) => a.info.id)).toEqual(["t3"]);
    expect(selectDoneThreads(state, "p1").map((a) => a.info.id)).toEqual(["t2", "t1"]);
  });

  it("leaves done threads and their subagents out of the running and needs-you counts", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["s1", 1, { type: "spawned", agent: info("s1", "t1") }],
        ["s1", 2, { type: "status", status: "waiting", activity: null }],
        ["t1", 3, { type: "status", status: "working", activity: null }],
      ),
    );
    expect(selectRunningCount(state, "p1")).toBe(2);
    expect(selectNeedsYou(state, "p1")).toHaveLength(1);

    const done = applyEvents(state, [{ seq: 5, agentId: "t1", at: 4, event: archived(true) }]);
    expect(isDone(done, done.agents.s1)).toBe(true);
    expect(selectRunningCount(done, "p1")).toBe(0);
    expect(selectNeedsYou(done, "p1")).toHaveLength(0);
  });

  it("offers Done after a thread finishes a turn, until it's archived or busy again", () => {
    const turn = stream(
      ["t1", 0, { type: "spawned", agent: info("t1") }],
      ["t1", 1, { type: "userMessage", turn: 1, text: "Fix it" }],
      ["t1", 2, { type: "status", status: "working", activity: null }],
      ["t1", 3, { type: "status", status: "idle", activity: null }],
    );
    const finished = applyEvents(initialAgentsState, turn);
    expect(finishedTurn(finished.agents.t1)).toBe(1);

    const again = applyEvents(finished, [
      { seq: 5, agentId: "t1", at: 4, event: { type: "userMessage", turn: 2, text: "More" } },
      { seq: 6, agentId: "t1", at: 5, event: { type: "status", status: "thinking", activity: null } },
    ]);
    expect(finishedTurn(again.agents.t1)).toBeNull();

    const archivedState = applyEvents(finished, [{ seq: 5, agentId: "t1", at: 4, event: archived(true) }]);
    expect(finishedTurn(archivedState.agents.t1)).toBeNull();

    const context = applyEvents(
      initialAgentsState,
      turn.map((env, i) => (i === 0 ? { ...env, event: { type: "spawned", agent: { ...info("t1"), kind: "context" } } } : env)),
    );
    expect(finishedTurn(context.agents.t1)).toBeNull();
  });
});

describe("hookRan", () => {
  const hook = (overrides: Partial<Extract<AgentEvent, { type: "hookRan" }>>): AgentEvent => ({
    type: "hookRan",
    extensionId: "muon-samples.guardrails",
    event: "PreToolUse",
    ok: true,
    decision: null,
    reason: null,
    rewrote: false,
    addedContext: false,
    ms: 12,
    ...overrides,
  });

  it("adds a line only when a hook changed something or failed", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, hook({})],
        ["t1", 2, hook({ decision: "deny", reason: "rm -rf / is blocked" })],
        ["t1", 3, hook({ event: "PostToolUse", addedContext: true })],
        ["t1", 4, hook({ ok: false })],
      ),
    );
    const items = state.agents.t1.transcript;
    expect(items.map((i) => i.kind)).toEqual(["hook", "hook", "hook"]);
    expect(items[0]).toMatchObject({ decision: "deny", reason: "rm -rf / is blocked", extensionId: "muon-samples.guardrails" });
  });
});

describe("external participants", () => {
  const river = {
    id: "acme.river/river",
    kind: "external" as const,
    name: "River",
    icon: null,
    source: "river.example.com",
    extensionId: "acme.river",
  };

  it("tracks who joined and folds a mention and its reply into the transcript", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "participantJoined", participant: river }],
        ["t1", 2, { type: "mentionSent", messageId: "m1", text: "@River thoughts?", to: [river.id] }],
        ["t1", 3, { type: "externalReplyStarted", messageId: "x1", participantId: river.id }],
        ["t1", 4, { type: "externalMessage", messageId: "x1", participantId: river.id, text: "Looks fine.", status: "done", error: null }],
        ["t1", 5, { type: "participantLeft", participantId: river.id }],
      ),
    );
    const agent = state.agents.t1;
    expect(agent.transcript.map((i) => i.kind)).toEqual(["mention", "external"]);
    expect(agent.transcript[0]).toMatchObject({ text: "@River thoughts?", to: [river.id] });
    expect(agent.transcript[1]).toMatchObject({ messageId: "x1", text: "Looks fine.", status: "done" });
    expect(agent.turn).toBe(0);
    expect(agent.participants).toEqual([]);
    expect(agent.everJoined[river.id]).toEqual(river);
  });

  it("keeps who asked when the agent started the exchange", () => {
    const question = { agentId: "t1", text: "Is the retry idempotent?", sharesThread: false };
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "externalReplyStarted", messageId: "x1", participantId: river.id, initiatedBy: "agent", question }],
        ["t1", 2, { type: "externalMessage", messageId: "x1", participantId: river.id, text: "Yes.", status: "done", error: null, initiatedBy: "agent" }],
      ),
    );
    expect(state.agents.t1.transcript[0]).toMatchObject({ kind: "external", question, text: "Yes.", status: "done" });
  });

  it("folds file requests, sent files and received files into the reply", () => {
    const request = {
      id: "fr_1",
      participantId: river.id,
      files: [{ path: "src/a.ts", bytes: 10, secret: false }],
      skipped: [],
      by: "agent" as const,
      reason: "To review it",
      suggestedGlob: "src/**",
    };
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "externalReplyStarted", messageId: "x1", participantId: river.id }],
        ["t1", 2, { type: "externalFilesRequested", messageId: "x1", request }],
        ["t1", 3, { type: "externalFilesResolved", messageId: "x1", requestId: "fr_1", decision: "allowAlways", rule: "src/**" }],
        ["t1", 4, { type: "externalFilesSent", messageId: "x1", participantId: river.id, files: [{ path: "src/a.ts", bytes: 10 }], skipped: [{ path: ".env", reason: "looks like a secret" }] }],
        [
          "t1",
          5,
          {
            type: "externalMessage",
            messageId: "x1",
            participantId: river.id,
            text: "Reviewed.",
            status: "done",
            error: null,
            files: [{ path: "artifact:external/river/review.md", bytes: 8 }],
          },
        ],
      ),
    );
    const items = state.agents.t1.transcript;
    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({
      kind: "external",
      key: "2",
      text: "Reviewed.",
      sent: [{ path: "src/a.ts", bytes: 10 }],
      skipped: [{ path: ".env", reason: "looks like a secret" }],
      received: [{ path: "artifact:external/river/review.md", bytes: 8 }],
      fileRequests: [{ request, decision: "allowAlways", rule: "src/**" }],
    });
  });

  it("shows a reply whose start was never recorded", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "externalMessage", messageId: "x1", participantId: river.id, text: "", status: "interrupted", error: null }],
      ),
    );
    expect(state.agents.t1.transcript[0]).toMatchObject({ kind: "external", status: "interrupted" });
  });
});

describe("reminders", () => {
  const reminder = { id: "r1", message: "Hi", trigger: [{ type: "at" as const, time: 10 }], state: "waiting" as const };

  it("keeps a reminder until it goes off, then leaves a line in the transcript", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "reminderSet", reminder }],
        ["t1", 2, { type: "reminderSet", reminder: { ...reminder, state: "blocked", blockedReason: "Its time passed" } }],
      ),
    );
    expect(state.agents.t1.reminders).toEqual([{ ...reminder, state: "blocked", blockedReason: "Its time passed" }]);

    const fired = applyEvents(state, [
      { seq: 4, agentId: "t1", at: 3, event: { type: "reminderFired", reminderId: "r1", message: "Hi", reason: "It's 18:10" } },
    ]);
    expect(fired.agents.t1.reminders).toEqual([]);
    expect(fired.agents.t1.transcript).toEqual([expect.objectContaining({ kind: "reminder", message: "Hi" })]);
  });

  it("drops a cancelled reminder without a trace in the transcript", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "reminderSet", reminder }],
        ["t1", 2, { type: "reminderCancelled", reminderId: "r1" }],
      ),
    );
    expect(state.agents.t1.reminders).toEqual([]);
    expect(state.agents.t1.transcript).toEqual([]);
  });
});

describe("scheduled threads", () => {
  const schedule = {
    prompt: "Run a linter audit",
    trigger: [{ type: "afterThreads" as const, threadIds: ["t0"], when: "allDone" as const }],
    state: "waiting" as const,
    base: { threadId: null, branch: "main" },
  };

  it("keeps the schedule through a block and an edit, and marks where it started", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(
        ["t1", 0, { type: "spawned", agent: info("t1") }],
        ["t1", 1, { type: "scheduled", schedule }],
        ["t1", 2, { type: "scheduleBlocked", reason: "t0 failed" }],
      ),
    );
    expect(state.agents.t1.schedule).toMatchObject({ state: "blocked", blockedReason: "t0 failed" });

    const later = applyEvents(state, [
      { seq: 4, agentId: "t1", at: 3, event: { type: "scheduleChanged", schedule: { ...schedule, prompt: "Lint it all" } } },
      { seq: 5, agentId: "t1", at: 4, event: { type: "scheduleFired", reason: "You ran it now" } },
    ]);
    expect(later.agents.t1.schedule).toMatchObject({ prompt: "Lint it all", state: "fired" });
    expect(later.agents.t1.transcript).toEqual([expect.objectContaining({ kind: "scheduleFired", reason: "You ran it now" })]);
  });

  it("folds a proposal and its answer into one transcript item", () => {
    const proposal = { id: "sp1", title: "Linter audit", prompt: "Lint", trigger: schedule.trigger, base: schedule.base };
    const proposed = stream(
      ["t1", 0, { type: "spawned", agent: info("t1") }],
      ["t1", 1, { type: "scheduleProposed", proposal }],
    );
    const pending = applyEvents(initialAgentsState, proposed);
    expect(pending.agents.t1.transcript[0]).toMatchObject({ kind: "scheduleProposal", state: "pending", threadId: null });

    const confirmed = applyEvents(initialAgentsState, [
      ...proposed,
      { seq: 3, agentId: "t1", at: 2, event: { type: "scheduleProposalResolved", proposalId: "sp1", threadId: "t2" } },
    ]);
    expect(confirmed.agents.t1.transcript).toHaveLength(1);
    expect(confirmed.agents.t1.transcript[0]).toMatchObject({ state: "confirmed", threadId: "t2" });

    const cancelled = applyEvents(initialAgentsState, [
      ...proposed,
      { seq: 3, agentId: "t1", at: 2, event: { type: "scheduleProposalResolved", proposalId: "sp1", threadId: null } },
    ]);
    expect(cancelled.agents.t1.transcript[0]).toMatchObject({ state: "cancelled" });
  });
});

describe("MCP server proposals", () => {
  it("fold a proposal and its answer into one transcript item", () => {
    const proposal = { id: "mp1", name: "linear", server: { type: "http", url: "https://mcp.linear.app/mcp" }, scope: "allProjects" as const, reason: "Tickets", details: [] };
    const proposed = stream(
      ["t1", 0, { type: "spawned", agent: info("t1") }],
      ["t1", 1, { type: "mcpServerProposed", proposal }],
    );
    expect(applyEvents(initialAgentsState, proposed).agents.t1.transcript[0]).toMatchObject({ kind: "mcpServerProposal", state: "pending", addedAs: null });

    const added = applyEvents(initialAgentsState, [
      ...proposed,
      { seq: 3, agentId: "t1", at: 2, event: { type: "mcpServerProposalResolved", proposalId: "mp1", addedAs: "linear-team" } },
    ]);
    expect(added.agents.t1.transcript).toHaveLength(1);
    expect(added.agents.t1.transcript[0]).toMatchObject({ state: "added", addedAs: "linear-team" });

    const cancelled = applyEvents(initialAgentsState, [
      ...proposed,
      { seq: 3, agentId: "t1", at: 2, event: { type: "mcpServerProposalResolved", proposalId: "mp1", addedAs: null } },
    ]);
    expect(cancelled.agents.t1.transcript[0]).toMatchObject({ state: "cancelled" });
  });
});

describe("finishedTurn after the user writes", () => {
  it("is gone once the user writes after the turn ended, e.g. only to an external agent", () => {
    const info = { id: "t", parentId: null, rootId: "t", projectId: "p", kind: "thread", title: "T", color: 0, options: { model: "m", effort: "high", mode: "autoEdit" }, cwd: "/", branch: null, forkedFrom: null, createdAt: 1 } as const;
    const events: AgentEvent[] = [
      { type: "spawned", agent: info as never },
      { type: "userMessage", turn: 1, text: "Hi" },
      { type: "status", status: "thinking", activity: null },
      { type: "status", status: "idle", activity: null },
    ];
    const envs = events.map((event, i) => ({ seq: i + 1, agentId: "t", at: i + 1, event }));
    const ended = applyEvents(initialAgentsState, envs).agents.t;
    expect(finishedTurn(ended)).toBe(1);
    const mentioned = applyEvents(applyEvents(initialAgentsState, envs), [
      { seq: 9, agentId: "t", at: 9, event: { type: "mentionSent", text: "@River hi", to: ["x/river"], attachments: [] } as never },
    ]).agents.t;
    expect(mentioned.transcript.at(-1)?.kind).toBe("mention");
    expect(finishedTurn(mentioned)).toBeNull();
  });
});

describe("layout suggestions", () => {
  const first = { id: "c1", profile: "muon.layouts/website", spec: null, title: "Website", reason: "The dev server is up" };
  const shared = { id: "ls_1", profile: null, spec: { sidebar: [], main: { panels: ["thread" as const] } }, title: "Review", reason: "" };

  it("puts each one in the transcript and keeps the latest, an agent's or a person's", () => {
    const state = applyEvents(
      initialAgentsState,
      [
        ...stream(["t1", 0, { type: "spawned", agent: info("t1") }], ["t1", 1, { type: "layoutSuggested", suggestion: first }]),
        { seq: 3, agentId: "t1", at: 2, by: "m_ana", event: { type: "layoutShared", suggestion: shared } },
      ],
    );
    const items = state.agents.t1.transcript;
    expect(items.map((i) => i.kind)).toEqual(["layout", "layout"]);
    expect(items[0]).toMatchObject({ suggestion: first, person: false });
    expect(items[0]).not.toHaveProperty("by");
    expect(items[1]).toMatchObject({ suggestion: shared, person: true, by: "m_ana", key: "3" });
    expect(state.agents.t1.layoutSuggestion).toBe(items[1]);
  });

  it("leaves out who, for the host's own user", () => {
    const state = applyEvents(
      initialAgentsState,
      stream(["t1", 0, { type: "spawned", agent: info("t1") }], ["t1", 1, { type: "layoutShared", suggestion: shared }]),
    );
    expect(state.agents.t1.layoutSuggestion).toMatchObject({ person: true });
    expect(state.agents.t1.layoutSuggestion).not.toHaveProperty("by");
  });
});
