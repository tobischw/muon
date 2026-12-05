import { describe, expect, it } from "vitest";
import type { AgentEvent, AgentInfo, Envelope, Patch } from "@/lib/protocol";
import { applyEvents, initialAgentsState, type StepsCollapse, type TranscriptItem } from "@/store/agents";
import { groupContaining, tidyTranscript, type StepGroup, type TranscriptEntry } from "./groups";

// ---- Builders: each item gets the next key, like event seqs ------------------------------------

let seq = 0;
const meta = () => ({ key: String(++seq), at: seq });

const user = (text = "Draw the flow"): TranscriptItem => ({ kind: "user", turn: 1, text, attachments: [], ...meta() });
const thinking = (text = "Hmm, the arrows cross."): TranscriptItem => ({ kind: "thinking", text, ...meta() });
const text = (body = "Let me try again."): TranscriptItem => ({ kind: "text", text: body, ...meta() });

function tool(name: string, opts: { id?: string; patch?: Patch; ok?: boolean; running?: boolean; child?: string } = {}): TranscriptItem {
  const m = meta();
  const id = opts.id ?? `c${m.key}`;
  return {
    kind: "tool",
    call: { id, name, title: `${name} ${id}`, detail: null, childAgentId: opts.child ?? null },
    result: opts.running
      ? null
      : { callId: id, ok: opts.ok ?? true, summary: "", output: "", patch: opts.patch ?? null, images: [] },
    finishedAt: opts.running ? null : m.at,
    ...m,
  };
}

/** A whole-file write: what it replaces is the previous version. */
const write = (path: string, before: string, after: string, id?: string) => tool("write_file", { id, patch: { path, before, after } });
const screenshot = (id?: string) => tool("screenshot", { id });
const read = (id?: string) => tool("read_file", { id });

const permission = (decision: "allowOnce" | null = "allowOnce"): TranscriptItem => ({
  kind: "permission",
  request: { id: `p${seq + 1}`, tool: "write_file", title: "Write", detail: null, suggestedRule: null },
  decision,
  ...meta(),
});

const V1 = "graph TD\n  A-->B";
const V2 = "graph LR\n  A-->B";
const V3 = "graph LR\n  A-->B-->C";

/** Three drafts of a diagram, each looked at; returns the transcript and the final write. */
function iteration(path = "artifact:flow.mmd") {
  const items = [
    user(),
    thinking("I'll draw it top-down."),
    write(path, "", V1),
    screenshot(),
    thinking(),
    write(path, V1, V2),
    screenshot(),
    text(),
    write(path, V2, V3),
    screenshot(),
    text("Here's the flow."),
  ];
  return { items, final: items[8] };
}

const auto = { auto: true };

function groups(entries: TranscriptEntry[]): StepGroup[] {
  return entries.flatMap((e) => (e.kind === "group" ? [e.group] : []));
}

function visibleKeys(entries: TranscriptEntry[]): string[] {
  return entries.flatMap((e) => (e.kind === "item" ? [e.item.key] : []));
}

const collapse = (fromCallId: string, toCallId: string, summary = "Tried three layouts"): StepsCollapse => ({
  key: String(++seq),
  fromCallId,
  toCallId,
  summary,
});

// ---- Automatic folding --------------------------------------------------------------------------

describe("automatic folding", () => {
  it("folds the drafts of a rewritten file and keeps the final write and what follows", () => {
    const { items, final } = iteration();
    const entries = tidyTranscript(items, [], auto);
    const [group] = groups(entries);
    expect(groups(entries)).toHaveLength(1);
    expect(group.label).toBe("Revised flow.mmd 3 times");
    expect(group.source).toBe("auto");
    expect(group.items.map((i) => i.key)).toEqual(items.slice(2, 8).map((i) => i.key));
    expect(group.steps).toBe(4);
    expect(group.key).toBe(`steps:${items[2].key}`);
    // The user's message and the intent before the first draft stay, as does everything from the final write on.
    expect(visibleKeys(entries)).toEqual([items[0], items[1], final, items[9], items[10]].map((i) => i.key));
  });

  it("is off when the setting is", () => {
    const { items } = iteration();
    expect(groups(tidyTranscript(items, [], { auto: false }))).toEqual([]);
  });

  it("keeps everything in order and loses nothing", () => {
    const { items } = iteration();
    const entries = tidyTranscript(items, [], auto);
    const flat = entries.flatMap((e) => (e.kind === "item" ? [e.item] : e.group.items));
    expect(flat).toEqual(items);
  });

  it("needs the same file written at least twice, with a check in between", () => {
    const once = [user(), write("a.ts", "", "const a = 1"), screenshot(), read(), text()];
    expect(groups(tidyTranscript(once, [], auto))).toEqual([]);

    const back = [user(), write("a.ts", "", "const a = 1"), thinking(), text(), write("a.ts", "const a = 1", "const a = 2")];
    expect(groups(tidyTranscript(back, [], auto))).toEqual([]);
  });

  it("leaves separate edits to different parts of a file alone", () => {
    const items = [
      user(),
      tool("edit_file", { patch: { path: "App.tsx", before: "import a from 'a'", after: "import a from 'a'\nimport b from 'b'" } }),
      read(),
      thinking(),
      tool("edit_file", { patch: { path: "App.tsx", before: "export function App() {", after: "export function App(props: Props) {" } }),
    ];
    expect(groups(tidyTranscript(items, [], auto))).toEqual([]);
  });

  it("folds an edit that reworks what an earlier edit wrote", () => {
    const items = [
      user(),
      tool("edit_file", { patch: { path: "App.tsx", before: "return null", after: "return <Grid cols={3} />" } }),
      tool("bash"),
      thinking(),
      tool("edit_file", { patch: { path: "App.tsx", before: "return <Grid cols={3} />", after: "return <Grid cols={2} />" } }),
    ];
    expect(groups(tidyTranscript(items, [], auto))[0]?.label).toBe("Revised App.tsx 2 times");
  });

  it("doesn't fold when another file is written in between", () => {
    const items = [user(), write("a.mmd", "", V1), screenshot(), write("b.css", "", "body { color: red }"), write("a.mmd", V1, V2)];
    expect(groups(tidyTranscript(items, [], auto))).toEqual([]);
  });

  it("never folds across the user's messages", () => {
    const items = [user(), write("a.mmd", "", V1), screenshot(), thinking(), user("Make it wider"), write("a.mmd", V1, V2), screenshot()];
    expect(groups(tidyTranscript(items, [], auto))).toEqual([]);
  });

  it("starts after anything that must stay: questions, subagents, permission cards, long prose", () => {
    const mustStay: TranscriptItem[] = [
      { kind: "question", request: { id: "q", questions: [] }, answers: null, state: "pending", ...meta() },
      tool("task", { child: "sub1" }),
      permission(),
      text("x".repeat(400)),
    ];
    for (const keep of mustStay) {
      const items = [user(), write("f.mmd", "", V1), screenshot(), keep, write("f.mmd", V1, V2), screenshot(), thinking(), write("f.mmd", V2, V3)];
      const [group] = groups(tidyTranscript(items, [], auto));
      expect(group.items.map((i) => i.key)).toEqual(items.slice(4, 7).map((i) => i.key));
      expect(group.label).toBe("Revised f.mmd 2 times");
    }
  });

  it("never hides a step that's still running", () => {
    const items = [user(), write("f.mmd", "", V1), screenshot(), tool("bash", { running: true }), write("f.mmd", V1, V2), thinking(), screenshot(), write("f.mmd", V2, V3)];
    const [group] = groups(tidyTranscript(items, [], auto));
    expect(group.items.some((i) => i.kind === "tool" && i.result === null)).toBe(false);
  });

  it("keeps the final write's own permission card with it", () => {
    const items = [user(), write("f.mmd", "", V1), screenshot(), thinking(), permission(), write("f.mmd", V1, V2)];
    const [group] = groups(tidyTranscript(items, [], auto));
    expect(group.items.map((i) => i.key)).toEqual(items.slice(1, 4).map((i) => i.key));
  });

  it("hides failed attempts inside a superseded run", () => {
    const items = [user(), write("f.mmd", "", V1), tool("bash", { ok: false }), thinking(), write("f.mmd", V1, V2)];
    expect(groups(tidyTranscript(items, [], auto))[0]?.items).toHaveLength(3);
  });

  it("skips runs too short to be worth a line", () => {
    const items = [user(), write("f.mmd", "", V1), screenshot(), write("f.mmd", V1, V2)];
    expect(groups(tidyTranscript(items, [], auto))).toEqual([]);
  });

  it("folds two files iterated on one after the other separately", () => {
    const first = iteration("artifact:a.mmd").items;
    const second = iteration("artifact:b.mmd").items.slice(1);
    const labels = groups(tidyTranscript([...first, ...second], [], auto)).map((g) => g.label);
    expect(labels).toEqual(["Revised a.mmd 3 times", "Revised b.mmd 3 times"]);
  });
});

// ---- The agent's own folds ----------------------------------------------------------------------

describe("folds the agent asked for", () => {
  it("folds its range, plus the reasoning right after it, under its summary", () => {
    const items = [user(), write("a.mmd", "", V1, "w1"), screenshot("s1"), thinking(), write("a.mmd", V1, V2, "w2"), text("Done.")];
    const [group] = groups(tidyTranscript(items, [collapse("w1", "s1")], { auto: false }));
    expect(group.label).toBe("Tried three layouts");
    expect(group.source).toBe("agent");
    expect(group.items.map((i) => i.key)).toEqual(items.slice(1, 4).map((i) => i.key));
    expect(group.steps).toBe(2);
  });

  it("wins over an automatic fold it overlaps, covering both", () => {
    const { items } = iteration();
    const [first, second] = [items[2], items[3]].map((i) => (i.kind === "tool" ? i.call.id : ""));
    const entries = tidyTranscript(items, [collapse(first, second, "Redrew the diagram")], auto);
    expect(groups(entries)).toHaveLength(1);
    const [group] = groups(entries);
    expect(group.label).toBe("Redrew the diagram");
    expect(group.items.map((i) => i.key)).toEqual(items.slice(2, 8).map((i) => i.key));
  });

  it("lets a later, overlapping fold replace an earlier one", () => {
    const items = [user(), read("r1"), write("a.mmd", "", V1, "w1"), screenshot("s1"), write("a.mmd", V1, V2, "w2")];
    const entries = tidyTranscript(items, [collapse("r1", "w1", "First"), collapse("w1", "s1", "Second")], { auto: false });
    expect(groups(entries).map((g) => g.label)).toEqual(["Second"]);
    expect(visibleKeys(entries)).toContain(items[1].key);
  });

  it("ignores ranges it can't place or that would hide something that must stay", () => {
    const items = [
      user(),
      write("a.mmd", "", V1, "w1"),
      { kind: "widget", widget: { id: "w", title: null, pinned: false, waiting: false, body: [], version: 1 }, submitted: null, runs: {}, ...meta() } as TranscriptItem,
      screenshot("s1"),
      permission(null),
      read("r1"),
    ];
    const cases = [collapse("missing", "s1"), collapse("s1", "w1"), collapse("w1", "s1"), collapse("s1", "r1")];
    for (const c of cases) expect(groups(tidyTranscript(items, [c], { auto: false }))).toEqual([]);
  });

  it("may hide settled permission cards and longer prose inside its range", () => {
    const items = [user(), permission(), write("a.mmd", "", V1, "w1"), text("x".repeat(400)), screenshot("s1")];
    const [group] = groups(tidyTranscript(items, [collapse("w1", "s1")], { auto: false }));
    expect(group.items).toHaveLength(3);
  });

  it("replays from the event stream", () => {
    const info: AgentInfo = {
      id: "t1",
      parentId: null,
      rootId: "t1",
      projectId: "p1",
      kind: "thread",
      title: "t",
      color: 0,
      options: { model: "m", effort: "high", mode: "fullAuto" },
      cwd: "/tmp",
      branch: null,
      forkedFrom: null,
      createdAt: 0,
    };
    const started = (id: string): AgentEvent => ({ type: "toolStarted", call: { id, name: "bash", title: id, detail: null, childAgentId: null } });
    const done = (id: string): AgentEvent => ({ type: "toolFinished", result: { callId: id, ok: true, summary: "", output: "", patch: null, images: [] } });
    const events: AgentEvent[] = [
      { type: "spawned", agent: info },
      { type: "userMessage", turn: 1, text: "Go" },
      started("a"),
      done("a"),
      started("b"),
      done("b"),
      started("c"),
      done("c"),
      { type: "stepsCollapsed", fromCallId: "a", toCallId: "b", summary: "Retried the build" },
    ];
    const envs = events.map((event, i): Envelope => ({ seq: i + 1, agentId: "t1", at: i, event }));
    const agent = applyEvents(initialAgentsState, envs).agents.t1;
    expect(agent.collapses).toEqual([{ key: "9", fromCallId: "a", toCallId: "b", summary: "Retried the build" }]);
    const [group] = groups(tidyTranscript(agent.transcript, agent.collapses, auto));
    expect(group.label).toBe("Retried the build");
    expect(group.steps).toBe(2);
  });
});

describe("groupContaining", () => {
  it("finds the fold a hidden item is in, for jumping to it", () => {
    const { items } = iteration();
    const entries = tidyTranscript(items, [], auto);
    expect(groupContaining(entries, items[4].key)?.label).toBe("Revised flow.mmd 3 times");
    expect(groupContaining(entries, items[8].key)).toBeNull();
  });
});
