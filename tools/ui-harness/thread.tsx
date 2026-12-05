// A running thread from fixtures, at /thread.html: tool rows, a thinking row, the live line, a
// task dock and the composer in steering mode, laid out as `AgentView` lays them out.
// `?theme=dark` renders dark mode; `?width=520` narrows the panel; `?rail=0` hides the sideline;
// `?view=subagent` shows a running subagent instead; `?measure=1` writes the column's edges and
// any element that scrolls sideways as JSON into `#measure`, for `--dump-dom`. `?repeats=1` starts
// with a finished turn of repeated finds and reads (folded), and `?open=1` opens every fold.
// `?steps=1` shows a turn's mixed stretch of commands, thinking and web reads (the commands fold);
// `?steps=tail` stops it while the commands are still the newest steps ("+N earlier").
// `?processes=1` runs a dev server and a long build (`?processes=one` just the server) in the
// process dock, `?pinned=1` pins a launch bar, a settings form and a widget waiting for the user,
// and `?docks=open` opens the pinned card, the process dock and the task dock.
import { StrictMode, useEffect } from "react";
import { createRoot } from "react-dom/client";
import { TooltipProvider } from "@/components/ui/tooltip";
import { AgentView } from "@/features/chat/AgentView";
import { useSideline } from "@/features/chat/sideline/store";
import { tidyTranscript } from "@/features/chat/tidy/groups";
import { useTidy } from "@/features/chat/tidy/store";
import { useExtensions } from "@/features/extensions/store";
import { useProcessDock } from "@/features/processes/dock-store";
import { useTaskDock } from "@/features/tasks/dock-store";
import { usePinnedDock } from "@/features/widgets/pinned-store";
import type { AgentInfo, ModelInfo, ProcessInfo, ToolCall, UiContributions, Widget, WidgetNode } from "@/lib/protocol";
import type { AgentState, TranscriptItem } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import "./harness.css";
import { AGENTS, MODELS, PROJECT } from "./fixtures";

const params = new URLSearchParams(location.search);
if (params.get("theme") === "dark") document.documentElement.classList.add("dark");
useSideline.setState({ shown: params.get("rail") !== "0" });

const GEMINI: ModelInfo = { ...MODELS[0], id: "gemini:gemini-4-neon", label: "Gemini 4 Neon", provider: "Google Gemini", providerId: "gemini" };
const ID = params.get("view") === "subagent" ? "s-run" : "t-run";
const now = Date.now();

let seq = 0;
const item = (body: Record<string, unknown>): TranscriptItem => ({ ...body, key: String(++seq), at: now - 60_000 }) as TranscriptItem;
const tool = (name: string, title: string, summary: string, ok = true): TranscriptItem => {
  const call: ToolCall = { id: `c${seq}`, name, title, detail: "…", childAgentId: null };
  return item({ kind: "tool", call, result: { callId: call.id, ok, summary, output: "…", patch: null, images: [] }, finishedAt: now });
};

/** A finished turn of looking around, as in a real thread: finds, then reads. */
const repeats = (): TranscriptItem[] => [
  item({ kind: "user", turn: 1, text: "How does the PR helper extension work?", attachments: [] }),
  tool("glob", "Find **/*pr-helper*", "1 file"),
  tool("glob", "Find **/*", "200 files"),
  tool("glob", "Find **/*", "200 files"),
  tool("glob", "Find src/sdk/**/*", "14 files"),
  tool("read_file", "Read src-tauri/resources/extensions/muon.pr-helper/muon-extension.json", "82 lines"),
  tool("read_file", "Read src-tauri/resources/extensions/muon.pr-helper/panel.html", "18 lines"),
  tool("read_file", "Read src-tauri/resources/extensions/muon.pr-helper/panel.js", "87 lines"),
  tool("read_file", "Read src-tauri/resources/extensions/muon.pr-helper/README.md", "24 lines"),
  item({ kind: "text", text: "It adds a panel that drafts a pull request from the thread's changes." }),
];

const thought = (text: string): TranscriptItem => item({ kind: "thinking", text });

/** Mid-turn: commands with thinking between them, then web reads around a search. */
const steps = (): TranscriptItem[] => [
  item({ kind: "user", turn: 1, text: "Put the new DMG background on the landing page", attachments: [] }),
  thought("I'll check the landing page in site/ first, then find the current DMG."),
  tool("bash", "Run ls site", "12 lines"),
  thought("I'll grab the current DMG from the latest release to see its background."),
  tool("bash", "Run gh release download --pattern '*.dmg'", "exit 1", false),
  tool("bash", "Run ls site/src/sections", "9 lines"),
  tool("bash", 'Run mkdir -p "$MUON_ARTIFACTS/dmg"', "exit 1", false),
  tool("bash", "Run cat site/src/sections/Hero.tsx", "64 lines"),
  thought("The hero takes a screenshot prop. The DMG is still mounted from earlier."),
  tool("bash", "Run hdiutil detach /Volumes/Muon", "1 line"),
  thought("Tauri may document how it lays out the DMG background."),
  ...(params.get("steps") === "tail"
    ? []
    : [
        tool("web_fetch", "Read: https://raw.githubusercontent.com/tauri-apps/tauri/dev/README.md", "url not in prior context", false),
        tool("web_search", "Searched: tauri v2 bundle macOS dmg background", "9 results"),
        thought("The bundler docs on GitHub should list the DMG options."),
        tool("web_fetch", "Read: https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler", "too many requests", false),
        thought("GitHub is rate limiting. I'll try the docs site instead."),
      ]),
];

const button = (label: string, command: string, icon: string, style: "primary" | "secondary" = "secondary"): WidgetNode => ({
  type: "button",
  label,
  style,
  icon,
  action: { kind: "run", command },
});
const pinned = (id: string, title: string, body: WidgetNode[], waiting = false): TranscriptItem => {
  const widget: Widget = { id, title, pinned: true, waiting, body, version: 1 };
  return item({ kind: "widget", widget, submitted: null, runs: {} });
};
/** A launch bar, a small settings form, and a question the agent waits on. */
const pins = (): TranscriptItem[] => [
  pinned("launch", "Dev server", [
    { type: "row", gap: "sm", children: [button("Start", "pnpm dev", "play", "primary"), button("Open preview", "open http://localhost:5173", "external-link")] },
  ]),
  pinned("settings", "Screenshot settings", [
    { type: "toggle", id: "retina", label: "Retina (2x)", value: true },
    { type: "select", id: "theme", label: "Themes", options: ["Light and dark", "Light", "Dark"], value: null },
    { type: "text_input", id: "width", label: "Panel width", placeholder: "520", multiline: null, value: null },
    { type: "button", label: "Apply", style: "secondary", icon: null, action: { kind: "submit" } },
  ]),
  pinned(
    "crop",
    "Crop",
    [
      {
        type: "choice",
        id: "crop",
        label: "Crop each screenshot to",
        options: [
          { label: "The panel", description: null },
          { label: "The whole window", description: null },
        ],
        multiple: null,
        value: null,
      },
    ],
    true,
  ),
];

const transcript: TranscriptItem[] = params.get("steps") ? steps() : [
  ...(params.get("repeats") ? repeats() : []),
  item({ kind: "user", turn: params.get("repeats") ? 2 : 1, text: "Capture crisp high-resolution screenshots of real app views", attachments: [] }),
  item({ kind: "thinking", text: "Looking for where the protocol types live before writing the fixture." }),
  tool("read_file", "Read src/lib/protocol.ts", "lines 578-612"),
  tool("read_file", "Read src/features/chat/Composer.tsx", "lines 1-120"),
  tool("grep", "Search for TaskDock in src", "3 matches"),
  ...(params.get("pinned") ? pins() : []),
];

const info: AgentInfo = {
  ...AGENTS["t-landing"].info,
  id: ID,
  ...(ID === "s-run" ? { kind: "subagent", parentId: "t-landing", rootId: "t-landing" } : { rootId: ID }),
  title: "Screenshots",
  options: { model: GEMINI.id, effort: "high", mode: "fullAuto" },
};
const agent: AgentState = {
  ...AGENTS["t-landing"],
  info,
  status: "thinking",
  activity: params.get("steps") === "1" ? "Reading a web page" : "Thinking",
  activeSince: now - 611_000,
  transcript,
  children: [],
  context: { model: GEMINI.id, promptTokens: 14_000, cachedTokens: 0, turnOutputTokens: 0, contextWindow: 200_000, maxOutputTokens: null, compactAt: 160_000 },
  tasks: ["Capture crisp high-resolution screenshots of real app views", "Crop to the panel", "Check both themes", "Commit"].map((title, i) => ({
    id: i + 1,
    title,
    detail: null,
    status: i === 0 ? "in_progress" : "pending",
    note: null,
    changeKey: null,
  })),
};

const command = (id: string, title: string, icon: string) => ({
  id,
  extensionId: id.split(".").slice(0, 2).join("."),
  title,
  category: "Harness",
  icon,
  action: { kind: "prompt" as const, text: "", send: false },
});
const contributions: UiContributions = {
  generation: 1,
  themes: [],
  editorThemes: [],
  commands: [command("muon.git.pr", "Open pull request", "lucide:git-pull-request"), command("muon.board.open", "Board", "lucide:kanban")],
  composerActions: [{ extensionId: "muon.git", command: "muon.git.pr", icon: null }],
  taskListActions: [{ extensionId: "muon.board", command: "muon.board.open", title: "Board", icon: null }],
  statusItems: [],
  previews: [],
  panels: [],
  mains: [],
  presetSuggestions: [],
  granted: {},
};

const proc = (id: string, command: string, fields: Partial<ProcessInfo>): ProcessInfo => ({
  id,
  agentId: ID,
  threadId: info.rootId,
  callId: null,
  command,
  cwd: "/Users/dev/muon",
  background: false,
  pid: 4242,
  startedAt: now - 30_000,
  endedAt: null,
  status: { state: "running" },
  ports: [],
  ...fields,
});
const processes: ProcessInfo[] = [
  proc("p-dev", "cd /Users/dev/muon && pnpm dev", { background: true, startedAt: now - 132_000, ports: [5173] }),
  proc("p-build", "cargo build --workspace --release", { startedAt: now - 47_000 }),
];
const shownProcesses = { "1": processes, one: processes.slice(0, 1) }[params.get("processes") ?? ""] ?? [];

useWorkspace.setState({ models: [...MODELS, GEMINI], projects: [{ id: PROJECT, name: "muon", path: "/Users/dev/muon", isGit: true }] });
useAgents.setState({ agents: { ...AGENTS, [ID]: agent }, processes: Object.fromEntries(shownProcesses.map((p) => [p.id, p])), lastSeq: 1 });
useProcessDock.setState({ open: params.get("docks") === "open" });
useTaskDock.setState({ open: params.get("docks") === "open" });
usePinnedDock.setState({ open: params.get("docks") === "open", closed: {} });
useExtensions.setState({ contributions });
if (params.get("open")) {
  const groups = tidyTranscript(transcript, [], { auto: true, repeats: { working: true } }).flatMap((e) => (e.kind === "group" ? [e.group] : []));
  for (const group of groups) useTidy.getState().setOpen(ID, group.key, true);
}

/** Left and right edges of what should share the column, in CSS px. */
function measure(): Record<string, [number, number] | string[]> {
  const box = (el: Element | null | undefined): [number, number] => {
    const r = el?.getBoundingClientRect();
    return r ? [Math.round(r.left * 10) / 10, Math.round(r.right * 10) / 10] : [NaN, NaN];
  };
  const textarea = document.querySelector("textarea");
  const textLeft = textarea ? textarea.getBoundingClientRect().left + parseFloat(getComputedStyle(textarea).paddingLeft) : NaN;
  const dock = document.querySelector('section[aria-label="Tasks"]');
  const live = [...document.querySelectorAll("kbd")].find((k) => k.textContent === "Esc")?.parentElement?.parentElement;
  return {
    "tool row": box(document.querySelector("[data-item-key] button")),
    "tool icon": box(document.querySelector("[data-item-key] button svg")),
    "tool meta": box(document.querySelector("[data-item-key] .font-mono")),
    "live line": box(live),
    "live dot": box(live?.querySelector('[role="img"]')),
    "live esc": box(live?.lastElementChild),
    "dock border": box(dock?.firstElementChild),
    "dock chevron": box(dock?.querySelector("svg")),
    "dock last": box(dock?.querySelector(":scope > div > div")?.lastElementChild),
    "composer border": box(document.querySelector("textarea")?.parentElement),
    "composer text": [Math.round(textLeft * 10) / 10, NaN],
    "attach icon": box(document.querySelector('[aria-label="Attach files"] svg')),
    "send button": box(document.querySelector('[aria-label="Send"]')),
    "dock bottom": [dock?.firstElementChild?.getBoundingClientRect().bottom ?? NaN, NaN],
    "footer top": [dock?.nextElementSibling?.getBoundingClientRect().top ?? NaN, NaN],
    "sideways": sideways(),
    "toolbar centers": toolbarCenters(),
  };
}

/** The vertical center of every icon and run of text in the composer's toolbar, as "what@y". */
function toolbarCenters(): string[] {
  const bar = document.querySelector(".\\@container");
  if (!bar) return [];
  const center = (r: DOMRect) => Math.round((r.top + r.height / 2) * 10) / 10;
  const icons = [...bar.querySelectorAll("svg")].map((svg) => `${svg.getAttribute("class")?.match(/lucide-[\w-]+/)?.[0] ?? "svg"}@${center(svg.getBoundingClientRect())}`);
  const texts: string[] = [];
  const walker = document.createTreeWalker(bar, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!node.textContent?.trim()) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    texts.push(`${node.textContent.trim()}@${center(range.getBoundingClientRect())}`);
  }
  return [...icons, ...texts];
}

/** Elements that can scroll sideways and have more to show: a scrollbar could flash on them. */
function sideways(): string[] {
  const found = [...document.querySelectorAll<HTMLElement>("#root *")].filter((el) => {
    const x = getComputedStyle(el).overflowX;
    return (x === "auto" || x === "scroll") && el.scrollWidth > el.clientWidth;
  });
  return found.map((el) => `${el.tagName.toLowerCase()}.${el.className} +${el.scrollWidth - el.clientWidth}px`);
}

function Harness() {
  useEffect(() => {
    if (!params.get("measure")) return;
    const id = setTimeout(() => {
      const out = document.createElement("pre");
      out.id = "measure";
      out.textContent = JSON.stringify(measure());
      document.body.append(out);
    }, 1000);
    return () => clearTimeout(id);
  }, []);
  return (
    <TooltipProvider>
      <div className="flex h-full justify-center bg-border">
        <section className="h-full min-w-0 bg-background" style={{ width: Number(params.get("width")) || "100%" }}>
          <AgentView agentId={ID} />
        </section>
      </div>
    </TooltipProvider>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Harness />
  </StrictMode>,
);
