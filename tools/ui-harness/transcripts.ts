// Transcripts for the fixture threads, as the reducer would have folded them: what each one said and
// did, so a page can show a thread in use rather than an empty one.
import type { Participant, PermissionRequest, QuestionRequest, ToolCall, Widget } from "@/lib/protocol";
import type { TranscriptItem } from "@/store/agents";

const now = Date.now();
let seq = 0;

type Body = TranscriptItem extends infer T ? (T extends TranscriptItem ? Omit<T, "key" | "at"> : never) : never;
const item = (body: Body, ago = 60_000): TranscriptItem => ({ ...body, key: String(++seq), at: now - ago }) as TranscriptItem;

export const user = (turn: number, text: string) => item({ kind: "user", turn, text, attachments: [] });
export const text = (value: string) => item({ kind: "text", text: value });
export const thinking = (value: string) => item({ kind: "thinking", text: value });
export const checkpoint = (turn: number) => item({ kind: "checkpoint", turn, sha: `4f2c9e${turn}a` });

/** A finished tool call; `summary` is what its row shows on the right. */
export function tool(name: string, title: string, summary: string, ok = true): TranscriptItem {
  const call: ToolCall = { id: `c${seq + 1}`, name, title, detail: null, childAgentId: null };
  return item({ kind: "tool", call, result: { callId: call.id, ok, summary, output: "", patch: null, images: [] }, finishedAt: now });
}

/** The `task` call that started a subagent; still running without `summary`. */
export function subagent(childAgentId: string, title: string, summary?: string): TranscriptItem {
  const call: ToolCall = { id: `c${seq + 1}`, name: "task", title, detail: null, childAgentId };
  const result = summary ? { callId: call.id, ok: true, summary, output: "", patch: null, images: [] } : null;
  return item({ kind: "tool", call, result, finishedAt: summary ? now : null });
}

export const widget = (value: Widget) => item({ kind: "widget", widget: value, submitted: null, runs: {} });
export const permission = (request: PermissionRequest) => item({ kind: "permission", request, decision: null });
export const question = (request: QuestionRequest) => item({ kind: "question", request, answers: null, state: "pending" });

/** Landing page refresh: reads and builds folded into a line each, a pinned preview, and two scouts, one still out. */
export const LANDING: TranscriptItem[] = [
  user(1, "Refresh the landing page's app shot for the new layout."),
  tool("read_file", "Read site/src/app-shot/AppShot.tsx", "142 lines"),
  tool("read_file", "Read site/src/app-shot/ThreadsPanel.tsx", "96 lines"),
  tool("read_file", "Read site/src/app-shot/timeline.ts", "210 lines"),
  tool("read_file", "Read site/src/app-shot/look.ts", "48 lines"),
  tool("bash", "Run pnpm site:build", "exit 2", false),
  tool("bash", "Run pnpm exec tsc -p site", "3 errors", false),
  tool("bash", "Run pnpm exec tsc -p site", "ok"),
  tool("bash", "Run pnpm site:build", "ok"),
  tool("bash", "Run pnpm exec vitest run site", "12 passed"),
  tool("bash", "Run pnpm site:preview --port 4173", "ok"),
  widget({
    id: "preview",
    title: "Site preview",
    pinned: true,
    waiting: false,
    version: 1,
    body: [
      {
        type: "row",
        gap: "sm",
        children: [
          { type: "button", label: "Open preview", style: "primary", icon: "external-link", action: { kind: "run", command: "open http://localhost:4173" } },
          { type: "button", label: "Rebuild", style: "secondary", icon: "refresh-cw", action: { kind: "run", command: "pnpm site:build" } },
        ],
      },
    ],
  }),
  text("The shot still has the old tab strip. I'll send two scouts."),
  subagent("s-landing", "Scout: landing page", "The landing page is the Vite + React site under site/"),
  subagent("s-features", "Scout: current feature set"),
];

export const LANDING_TASKS = [
  "Read the current app shot",
  "Map the new layout",
  "Add the activity bar",
  "Rebuild the bottom stack",
  "Update the timeline tests",
];

/** Ticket board: two finished turns, each closed by a checkpoint, the second about swimlanes. */
export const TICKETS: TranscriptItem[] = [
  user(1, "Add a ticket board extension that shows every thread's tasks as cards."),
  tool("read_file", "Read docs/extensions-design.md", "lines 1-180"),
  tool("read_file", "Read src-tauri/resources/extensions/muon.pr-helper/muon-extension.json", "82 lines"),
  tool("write_file", "Write src-tauri/resources/extensions/muon.ticket-board/board.js", "+141"),
  tool("write_file", "Write src-tauri/resources/extensions/muon.ticket-board/board-panel.js", "+402"),
  text("The board is a panel in `muon.ticket-board`. Dragging a card between columns edits that thread's task list."),
  checkpoint(1),
  user(2, "Group the cards in one swimlane per thread, and keep each card in its own lane."),
  tool("read_file", "Read src-tauri/resources/extensions/muon.ticket-board/board.js", "141 lines"),
  tool("edit_file", "Edit src-tauri/resources/extensions/muon.ticket-board/board.js", "+26 −3"),
  tool("edit_file", "Edit src-tauri/resources/extensions/muon.ticket-board/board-panel.js", "+30 −2"),
  tool("bash", "Run node --test src-tauri/resources/extensions/muon.ticket-board", "exit 1", false),
  tool("edit_file", "Edit src-tauri/resources/extensions/muon.ticket-board/board.js", "+1 −1"),
  tool("bash", "Run node --test src-tauri/resources/extensions/muon.ticket-board", "24 passed"),
  text("Cards now sit in one lane per thread. `canDrop` refuses a drop into another thread's lane, so a card can't leave its own list."),
  checkpoint(2),
];

export const FLAKY_QUESTION: QuestionRequest = {
  id: "q-fixture",
  questions: [
    {
      question: "Delete the old snapshot fixture?",
      header: "Fixture",
      options: [
        { label: "Delete it", description: null },
        { label: "Convert it to v2", description: null },
        { label: "Load it after the migration", description: null },
      ],
      multiSelect: false,
    },
  ],
};

export const FLAKY_PERMISSION: PermissionRequest = {
  id: "p-test",
  tool: "bash",
  title: "Run cargo test -p muon-core sync",
  detail: null,
  suggestedRule: "cargo test *",
};

/** Fix flaky sync test: test loops folded, a finding, a pinned tally, and two requests waiting. */
export const FLAKY: TranscriptItem[] = [
  user(1, "The sync test fails about one run in five. Find out why and fix it."),
  tool("bash", "Run cargo test -p muon-core sync", "ok"),
  tool("bash", "Run cargo test -p muon-core sync", "exit 101", false),
  tool("bash", "Run cargo test -p muon-core sync", "ok"),
  tool("bash", "Run cargo test -p muon-core sync -- --nocapture", "exit 101", false),
  tool("bash", "Run cargo test -p muon-core sync -- --nocapture", "ok"),
  tool("read_file", "Read crates/muon-core/src/store.rs", "lines 210-288"),
  text("It fails when the test loads `sync-v1.snap`, an old fixture, before the migration has run. Running the tests one at a time hides it."),
  widget({
    id: "runs",
    title: "Sync test runs",
    pinned: true,
    waiting: false,
    version: 1,
    body: [
      {
        type: "row",
        gap: "lg",
        children: [
          { type: "stat", label: "Runs", value: "40", change: null },
          { type: "stat", label: "Failed", value: "7", change: null },
          { type: "stat", label: "Fail rate", value: "18%", change: null },
        ],
      },
      {
        type: "row",
        gap: "sm",
        children: [
          { type: "button", label: "Run 20 more", style: "primary", icon: "play", action: { kind: "run", command: "scripts/loop-test.sh sync 20" } },
          { type: "button", label: "Open log", style: "secondary", icon: "file-text", action: { kind: "run", command: "open target/sync-runs.log" } },
        ],
      },
    ],
  }),
  question(FLAKY_QUESTION),
  permission(FLAKY_PERMISSION),
];

/** A finished reply from River; with `asked`, the thread's agent asked it, not the user. */
function external(messageId: string, reply: string, asked?: string): TranscriptItem {
  return item({
    kind: "external",
    messageId,
    participantId: "river",
    text: reply,
    status: "done",
    error: null,
    sent: [],
    skipped: [],
    received: [],
    fileRequests: [],
    ...(asked ? { question: { agentId: "t-branches", text: asked, sharesThread: true } } : {}),
  });
}

export const RIVER: Participant = { id: "river", kind: "external", name: "River", icon: null, source: "river.example.com", extensionId: null };

/** Clean up merged branches: the user asks River, then the thread's agent asks River on its own. */
export const BRANCHES: TranscriptItem[] = [
  user(1, "Delete the local branches that are merged into main."),
  tool("bash", "Run git branch --merged main", "14 lines"),
  text("Fourteen branches are merged. `release/0.4` is one of them, so I'll leave it until you say."),
  item({ kind: "mention", text: "@River is release/0.4 still needed after the 0.4.1 patch?", to: [RIVER.id], attachments: [] }),
  external("m-1", "No. 0.4.1 shipped from main, so `release/0.4` can go."),
  user(2, "Delete them, and check with River before touching any muon/ branch."),
  external(
    "m-2",
    "Only `muon/activity-bar-7f2c` and `muon/stack-cards-91ab`.",
    "Which muon/ branches still back an open pull request?",
  ),
];
