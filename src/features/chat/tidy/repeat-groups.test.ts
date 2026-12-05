import { describe, expect, it } from "vitest";
import type { TranscriptItem } from "@/store/agents";
import { tidyTranscript, type StepGroup, type TranscriptEntry } from "./groups";

let seq = 0;
const meta = () => ({ key: String(++seq), at: seq });

const user = (): TranscriptItem => ({ kind: "user", turn: 1, text: "Look at the extension", attachments: [], ...meta() });
const text = (body = "Found it."): TranscriptItem => ({ kind: "text", text: body, ...meta() });
const thinking = (): TranscriptItem => ({ kind: "thinking", text: "Hmm.", ...meta() });

interface ToolOptions {
  summary?: string;
  ok?: boolean;
  running?: boolean;
  child?: string;
  images?: string[];
}

function tool(name: string, title: string, opts: ToolOptions = {}): TranscriptItem {
  const m = meta();
  const id = `c${m.key}`;
  return {
    kind: "tool",
    call: { id, name, title, detail: null, childAgentId: opts.child ?? null },
    result: opts.running
      ? null
      : { callId: id, ok: opts.ok ?? true, summary: opts.summary ?? "", output: "", patch: null, images: opts.images ?? [] },
    finishedAt: opts.running ? null : m.at,
    ...m,
  };
}

const read = (path: string, summary = "10 lines", opts: ToolOptions = {}) => tool("read_file", `Read ${path}`, { summary, ...opts });
const find = (pattern: string) => tool("glob", `Find ${pattern}`, { summary: "3 files" });
const grep = (pattern: string) => tool("grep", `Search ${pattern}`, { summary: "1 match in 1 file" });
const run = (command: string, opts: ToolOptions = {}) => tool("bash", `Run ${command}`, opts);

const done = { repeats: { working: false } } as const;
const working = { repeats: { working: true } } as const;

function tidy(items: TranscriptItem[], options: Parameters<typeof tidyTranscript>[2] = { auto: false, ...done }) {
  return tidyTranscript(items, [], options);
}

function groups(entries: TranscriptEntry[]): StepGroup[] {
  return entries.flatMap((e) => (e.kind === "group" ? [e.group] : []));
}

describe("repeated tool calls", () => {
  it("folds two adjacent reads into one line", () => {
    const items = [user(), read("src/a.ts", "82 lines"), read("src/b/panel.html", "lines 1–18"), text()];
    const [group, ...rest] = groups(tidy(items));
    expect(rest).toEqual([]);
    expect(group).toMatchObject({
      source: "repeat",
      tool: "read_file",
      label: "Read 2 files",
      detail: "a.ts, panel.html",
      count: "100 lines",
      steps: 2,
      key: `steps:${items[1].key}`,
    });
    expect(group.items).toEqual(items.slice(1, 3));
  });

  it("leaves a single call alone", () => {
    expect(groups(tidy([user(), read("a.ts"), text()]))).toEqual([]);
  });

  it("is off unless asked for", () => {
    expect(groups(tidy([user(), read("a.ts"), read("b.ts"), text()], { auto: false }))).toEqual([]);
  });

  it("names the one target when it's the same each time", () => {
    const [group] = groups(tidy([read("src/a.ts", "lines 1–10"), read("src/a.ts", "lines 11–20"), text()]));
    expect(group).toMatchObject({ label: "Read a.ts 2 times", count: "20 lines" });
    expect(group.detail).toBeUndefined();
  });

  it("folds finds and searches together", () => {
    const items = [find("**/*pr-helper*"), find("**/*"), find("**/*"), grep("panel"), text()];
    const [group] = groups(tidy(items));
    expect(group).toMatchObject({ label: "Searched 3 patterns", detail: "**/*pr-helper*, **/*, panel", tool: "glob", steps: 4 });
    expect(group.count).toBeUndefined();
  });

  it("splits where the kind of call changes", () => {
    const items = [find("**/*"), find("src/**"), read("a.json"), read("panel.js"), read("README.md"), text()];
    expect(groups(tidy(items)).map((g) => g.label)).toEqual(["Searched 2 patterns", "Read 3 files"]);
  });

  it("folds commands, but not a started background process", () => {
    const items = [run("cargo test"), run("pnpm build"), tool("bash", "Start pnpm dev"), run("ls"), text()];
    const [group, ...rest] = groups(tidy(items));
    expect(rest).toEqual([]);
    expect(group).toMatchObject({ label: "Ran 2 commands", detail: "cargo test, pnpm build" });
  });

  it("folds any other tool with itself", () => {
    const poll = () => tool("process_output", "Read process output");
    expect(groups(tidy([poll(), poll(), poll(), text()]))[0].label).toBe("Read process output 3 times");
  });

  it("breaks on anything in between", () => {
    for (const between of [text(), thinking(), user(), tool("edit_file", "Edit a.ts")]) {
      expect(groups(tidy([read("a.ts"), between, read("b.ts"), text()]))).toEqual([]);
    }
  });

  it("keeps a failed call as its own row, splitting the run around it", () => {
    const failed = read("missing.ts", "not found", { ok: false });
    const items = [read("a.ts"), failed, read("b.ts"), read("c.ts"), text()];
    const entries = tidy(items);
    expect(groups(entries).map((g) => g.label)).toEqual(["Read 2 files"]);
    expect(entries.some((e) => e.kind === "item" && e.item === failed)).toBe(true);
  });

  it("never folds calls that show something: subagents and images", () => {
    const subagent = () => tool("task", "Explore", { child: "sub" });
    const image = () => read("shot.png", "image", { images: ["shot.png"] });
    expect(groups(tidy([subagent(), subagent(), image(), image(), text()]))).toEqual([]);
  });

  describe("while the agent works", () => {
    it("keeps the run at the end open", () => {
      const items = [user(), read("a.ts"), read("b.ts")];
      expect(groups(tidy(items, { auto: false, ...working }))).toEqual([]);
      expect(groups(tidy(items, { auto: false, ...done }))).toHaveLength(1);
    });

    it("keeps a run open while one of its calls still runs", () => {
      const items = [read("a.ts"), read("b.ts"), read("c.ts", "", { running: true }), text()];
      expect(groups(tidy(items, { auto: false, ...working }))).toEqual([]);
    });

    it("folds a run once something else follows it", () => {
      const items = [read("a.ts"), read("b.ts"), grep("x")];
      expect(groups(tidy(items, { auto: false, ...working })).map((g) => g.label)).toEqual(["Read 2 files"]);
    });

    it("lets a call cut off by a stop end the run", () => {
      const items = [read("a.ts"), read("b.ts"), read("c.ts", "", { running: true })];
      expect(groups(tidy(items, { auto: false, ...done }))[0].items).toEqual(items.slice(0, 2));
    });
  });

  describe("inside other folds", () => {
    it("doesn't fold again inside the agent's own fold", () => {
      const items = [read("a.ts"), read("b.ts"), read("c.ts"), text("Short."), tool("collapse_steps", "Collapse steps"), text()];
      const collapse = { key: "k", fromCallId: callId(items[0]), toCallId: callId(items[2]), summary: "Looked around" };
      const found = groups(tidyTranscript(items, [collapse], { auto: false, ...done }));
      expect(found.map((g) => [g.source, g.label])).toEqual([["agent", "Looked around"]]);
      expect(found[0].items).toEqual(items.slice(0, 3));
    });

    it("folds the calls next to it on their own", () => {
      const items = [read("a.ts"), read("b.ts"), grep("x"), grep("y"), text(), tool("collapse_steps", "Collapse steps")];
      const collapse = { key: "k", fromCallId: callId(items[0]), toCallId: callId(items[1]), summary: "Read the setup" };
      const found = groups(tidyTranscript(items, [collapse], { auto: false, ...done }));
      expect(found.map((g) => [g.source, g.label])).toEqual([
        ["agent", "Read the setup"],
        ["repeat", "Searched 2 patterns"],
      ]);
    });
  });
});

function callId(item: TranscriptItem): string {
  if (item.kind !== "tool") throw new Error("not a tool call");
  return item.call.id;
}
