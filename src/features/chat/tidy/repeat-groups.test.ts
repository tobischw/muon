import { describe, expect, it } from "vitest";
import type { TranscriptItem } from "@/store/agents";
import { tidyTranscript, type StepGroup, type TranscriptEntry } from "./groups";

let seq = 0;
const meta = () => ({ key: String(++seq), at: seq });

const user = (): TranscriptItem => ({ kind: "user", turn: 1, text: "Look at the extension", attachments: [], ...meta() });
const text = (body = "Found it."): TranscriptItem => ({ kind: "text", text: body, ...meta() });
const thinking = (): TranscriptItem => ({ kind: "thinking", text: "Hmm.", ...meta() });
const turnEnd = (): TranscriptItem => ({ kind: "turnEnd", turn: 1, ms: 1000, ...meta() });

interface ToolOptions {
  detail?: string;
  description?: string;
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
    call: { id, name, title, detail: opts.detail ?? null, childAgentId: opts.child ?? null, description: opts.description },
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
const run = (command: string, opts: ToolOptions = {}) => tool("bash", `Run ${command}`, { detail: command, ...opts });
const fetch = (url: string, opts: ToolOptions = {}) => tool("web_fetch", `Read: ${url}`, opts);
const webSearch = (query: string) => tool("web_search", `Searched: ${query}`, { summary: "9 results" });
const failed = { ok: false, summary: "exit 1" };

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

  it("folds looking around in several ways into one line, counting each", () => {
    const items = [find("**/*"), find("src/**"), read("a.json"), run("ls"), read("panel.js"), text()];
    const [group, ...rest] = groups(tidy(items));
    expect(rest).toEqual([]);
    expect(group).toMatchObject({ label: "Searched the code 2 times, read 2 files, ran a command", tool: "glob", steps: 5 });
    expect(group.detail).toBeUndefined();
  });

  it("takes three calls to fold kinds together", () => {
    expect(groups(tidy([read("a.ts"), grep("x"), text()]))).toEqual([]);
    expect(groups(tidy([read("a.ts"), grep("x"), run("ls"), text()])).map((g) => g.label)).toEqual(["Read a file, searched the code, ran a command"]);
  });

  it("splits where another kind of tool comes in", () => {
    const poll = () => tool("process_output", "Read process output");
    const items = [read("a.json"), read("panel.js"), poll(), poll(), read("README.md"), text()];
    expect(groups(tidy(items)).map((g) => g.label)).toEqual(["Read 2 files", "Read process output 2 times"]);
  });

  it("folds commands, but not a started background process", () => {
    const items = [run("cargo test"), run("pnpm build"), tool("bash", "Start pnpm dev"), run("ls"), text()];
    const [group, ...rest] = groups(tidy(items));
    expect(rest).toEqual([]);
    expect(group).toMatchObject({ label: "Ran 2 commands", detail: "Run tests, Build the project" });
  });

  it("lists what each command was for, in the agent's words when it gave them", () => {
    const items = [
      run("git status --short; git log --oneline -3", { description: "Check repo status" }),
      run("rm -rf .git node_modules && cp -R . /tmp/app", { description: "Copy the scaffold in" }),
      run("pnpm install"),
      run("pnpm install"),
      text(),
    ];
    const [group] = groups(tidy(items));
    expect(group).toMatchObject({ label: "Ran 4 commands", detail: "Check repo status, Copy the scaffold in, Install dependencies" });
  });

  it("names the sites of fetched pages", () => {
    const items = [fetch("https://elevenlabs.io/docs/api-reference/music"), fetch("https://www.elevenlabs.io/docs/x"), fetch("https://docs.anthropic.com/a"), text()];
    expect(groups(tidy(items))[0]).toMatchObject({ label: "Fetched 3 pages", detail: "elevenlabs.io, docs.anthropic.com" });
  });

  it("folds any other tool with itself", () => {
    const poll = () => tool("process_output", "Read process output");
    expect(groups(tidy([poll(), poll(), poll(), text()]))[0].label).toBe("Read process output 3 times");
  });

  it("folds the thinking between calls in with them", () => {
    const items = [read("a.ts"), thinking(), read("b.ts"), text()];
    const [group] = groups(tidy(items));
    expect(group).toMatchObject({ label: "Read 2 files", steps: 2 });
    expect(group.items).toEqual(items.slice(0, 3));
  });

  it("leaves thinking before and after a run outside it", () => {
    const items = [thinking(), read("a.ts"), read("b.ts"), thinking(), text()];
    expect(groups(tidy(items))[0].items).toEqual(items.slice(1, 3));
  });

  it("breaks on prose, a user message, a card, a subagent or an edit", () => {
    const permission: TranscriptItem = {
      kind: "permission",
      request: { id: "p", tool: "bash", title: "Run", detail: null, suggestedRule: null },
      decision: "allowOnce",
      ...meta(),
    };
    const subagent = tool("task", "Explore", { child: "sub" });
    const edit = tool("edit_file", "Edit a.ts");
    for (const between of [text(), user(), permission, subagent, edit]) {
      expect(groups(tidy([read("a.ts"), between, read("b.ts"), text()]))).toEqual([]);
    }
  });

  it("never folds edits and writes", () => {
    const edit = () => tool("edit_file", "Edit a.ts");
    const write = () => tool("write_file", "Write b.ts");
    expect(groups(tidy([edit(), edit(), write(), write(), text()]))).toEqual([]);
  });

  it("folds failed calls in and counts them", () => {
    const items = [read("a.ts"), read("missing.ts", "not found", { ok: false }), read("b.ts"), text()];
    const [group] = groups(tidy(items));
    expect(group).toMatchObject({ label: "Read 3 files", failed: 1, steps: 3 });
    expect(groups(tidy([read("a.ts"), read("b.ts"), text()]))[0].failed).toBeUndefined();
  });

  it("keeps the failed call a turn ended on below the line", () => {
    const items = [run("ls"), run("cat a"), run("make", failed), thinking(), turnEnd()];
    const [group] = groups(tidy(items));
    expect(group.items).toEqual(items.slice(0, 2));
    expect(group.failed).toBeUndefined();
    // When the agent went on to say something, the failure folds with the rest.
    const answered = [run("ls"), run("cat a"), run("make", failed), text()];
    expect(groups(tidy(answered))[0]).toMatchObject({ label: "Ran 3 commands", failed: 1 });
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

    it("folds all but its newest calls while it grows", () => {
      const items = [user(), run("ls"), thinking(), run("cat a"), run("cat b", failed), run("cat c"), thinking()];
      const [group, ...rest] = groups(tidy(items, { auto: false, ...working }));
      expect(rest).toEqual([]);
      expect(group).toMatchObject({ label: "+2 earlier", detail: "List files, Read a", key: `steps:${items[1].key}` });
      expect(group.items).toEqual(items.slice(1, 4));
      // Once the agent is done, the whole run folds under the same key, so an opened line stays open.
      const [whole] = groups(tidy(items, { auto: false, ...done }));
      expect(whole).toMatchObject({ label: "Ran 4 commands", failed: 1, key: group.key });
    });

    it("keeps a call that still runs open, with the ones after it", () => {
      const items = [run("a"), run("b"), run("c"), run("d", { running: true }), run("e"), run("f"), text()];
      const [group] = groups(tidy(items, { auto: false, ...working }));
      expect(group.items).toEqual(items.slice(0, 3));
    });

    it("folds a run once something else follows it", () => {
      const items = [read("a.ts"), read("b.ts"), tool("process_output", "Read process output")];
      expect(groups(tidy(items, { auto: false, ...working })).map((g) => g.label)).toEqual(["Read 2 files"]);
    });

    it("lets a call cut off by a stop end the run", () => {
      const items = [read("a.ts"), read("b.ts"), read("c.ts", "", { running: true })];
      expect(groups(tidy(items, { auto: false, ...done }))[0].items).toEqual(items.slice(0, 2));
    });
  });

  describe("the user's stretch of mixed steps", () => {
    // A thread mid-turn: commands with thinking between, then web reads around a search.
    const stretch = () => [
      user(),
      thinking(),
      run("ls site"),
      thinking(),
      run("gh release download", failed),
      run("ls site/src/sections"),
      run('mkdir -p "$MUON_ARTIFACTS"', failed),
      run("cat site/src/sections/Hero.tsx"),
      thinking(),
      run("hdiutil detach"),
      thinking(),
      fetch("https://raw.githubusercontent.com/a", { ok: false, summary: "url not in prior context" }),
      webSearch("tauri v2 bundle macOS dmg background"),
      thinking(),
      fetch("https://github.com/b", { ok: false, summary: "too many requests" }),
      thinking(),
    ];

    it("folds the commands and web steps as one phase, keeping the newest open", () => {
      const items = stretch();
      const entries = tidy(items, { auto: false, ...working });
      const [group, ...rest] = groups(entries);
      expect(rest).toEqual([]);
      expect(group).toMatchObject({ label: "+7 earlier", failed: 3, steps: 7 });
      expect(group.items).toEqual(items.slice(2, 12));
      const shown = entries.map((e) => (e.kind === "group" ? e.group.label : e.item.kind === "tool" ? e.item.call.title : e.item.kind));
      expect(shown).toEqual([
        "user",
        "thinking",
        "+7 earlier",
        "Searched: tauri v2 bundle macOS dmg background",
        "thinking",
        "Read: https://github.com/b",
        "thinking",
      ]);
    });

    it("says what the phase did once the agent stops, leaving out the call it stopped on", () => {
      const items = stretch();
      const [group] = groups(tidy(items, { auto: false, ...done }));
      expect(group).toMatchObject({ label: "Ran 6 commands, fetched a page, searched the web", failed: 3, tool: "bash" });
      expect(group.items).toEqual(items.slice(2, 13));
    });

    it("folds the earlier commands while they're still the newest steps", () => {
      const items = stretch().slice(0, 11);
      const [group] = groups(tidy(items, { auto: false, ...working }));
      expect(group).toMatchObject({ label: "+4 earlier", failed: 2 });
      expect(group.items).toEqual(items.slice(2, 7));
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
