// The script of the hero product shot: a project with several agents at work, as pure data,
// and `frameAt`, which says what every row, task and card shows at a given second. The
// component only ticks a clock and renders the frame, so the story can be tested here.
//
// Events repeat every LOOP_SECONDS. Timers of agents that work through the whole loop keep
// counting across loops, so they never jump back when it restarts.

export const LOOP_SECONDS = 24;

/** A rough model output rate, so token counts grow with active time. */
const TOKENS_PER_SECOND = 140;

/** The moment shown when motion is reduced: subagents in parallel, one done, one just spawned. */
export const STILL_SECONDS = 14;

/** Finished calls an open subagent card lists above the running one. */
const CARD_STEPS = 2;

export type AgentStatus = "working" | "waiting" | "done";
export type TaskStatus = "pending" | "in_progress" | "done";
export type AgentKind = "thread" | "subagent" | "fork";

/** A finished tool call, as a step list shows it: "Edit src/app.ts", "+12 −3". */
export interface Step {
  title: string;
  summary: string;
}

interface ScriptedStep extends Step {
  /** Loop second the call starts. Negative: it ran before the loop's first frame. */
  at: number;
}

interface ScriptedTask {
  title: string;
  initial: TaskStatus;
  /** Status changes in loop seconds, in order. */
  changes?: readonly (readonly [at: number, status: TaskStatus])[];
}

interface ScriptedAgent {
  id: string;
  title: string;
  kind: AgentKind;
  parentId?: string;
  /** Active time behind it at the loop's first frame, in seconds. */
  baseSeconds: number;
  /** Loop second it's spawned; absent when it's there from the start. */
  spawnAt?: number;
  /** Loop second it finishes, with the summary its row then shows. */
  done?: { at: number; summary: string };
  /** Blocked on the user for the whole loop, with this activity line. */
  waitingOn?: string;
  /** Delegates its work: its activity names the subagents it waits on. */
  waitsOnSubagents?: boolean;
  /** Tool calls; for agents active the whole loop they repeat every loop. */
  steps?: readonly ScriptedStep[];
  tasks?: readonly ScriptedTask[];
}

const SCRIPT: readonly ScriptedAgent[] = [
  {
    id: "apple-pay",
    title: "Add Apple Pay",
    kind: "thread",
    baseSeconds: 252,
    waitsOnSubagents: true,
    tasks: [
      { title: "Read the checkout flow", initial: "done" },
      { title: "Add the Apple Pay button and payment sheet", initial: "in_progress", changes: [[9, "done"]] },
      { title: "Validate the merchant session on the server", initial: "pending", changes: [[11, "in_progress"]] },
      { title: "Cover checkout with tests", initial: "in_progress" },
      { title: "Run the full test suite", initial: "pending" },
    ],
  },
  {
    id: "payment-sheet",
    title: "Payment sheet",
    kind: "subagent",
    parentId: "apple-pay",
    baseSeconds: 96,
    done: { at: 9, summary: "Added ApplePayButton and the payment sheet" },
    steps: [
      { at: -9, title: "Read src/checkout/CheckoutForm.tsx", summary: "212 lines" },
      { at: -6, title: "Search PaymentRequest", summary: "4 matches in 2 files" },
      { at: -3, title: "Write src/checkout/ApplePayButton.tsx", summary: "+64" },
      { at: 0.5, title: "Edit src/checkout/CheckoutForm.tsx", summary: "+18 −3" },
      { at: 3.5, title: "Edit src/checkout/usePaymentSheet.ts", summary: "+41" },
      { at: 6.5, title: "Run pnpm tsc --noEmit", summary: "exit 0" },
    ],
  },
  {
    id: "checkout-tests",
    title: "Checkout tests",
    kind: "subagent",
    parentId: "apple-pay",
    baseSeconds: 88,
    steps: [
      { at: 0, title: "Read src/checkout/CheckoutForm.test.tsx", summary: "96 lines" },
      { at: 3, title: "Write src/checkout/ApplePayButton.test.tsx", summary: "+72" },
      { at: 7, title: "Run pnpm vitest checkout", summary: "exit 0" },
      { at: 10, title: "Edit src/checkout/fallback.test.tsx", summary: "+28" },
      { at: 14, title: "Run pnpm vitest checkout", summary: "exit 0" },
      { at: 17, title: "Write e2e/apple-pay.spec.ts", summary: "+55" },
      { at: 21, title: "Run pnpm playwright test apple-pay", summary: "exit 0" },
    ],
    tasks: [
      { title: "Unit tests for ApplePayButton", initial: "in_progress", changes: [[6, "done"]] },
      { title: "Fall back to the card form", initial: "pending", changes: [[6, "in_progress"], [15, "done"]] },
      { title: "End-to-end: pay with Apple Pay", initial: "pending", changes: [[15, "in_progress"]] },
    ],
  },
  {
    id: "merchant-validation",
    title: "Merchant validation",
    kind: "subagent",
    parentId: "apple-pay",
    baseSeconds: 0,
    spawnAt: 11,
    steps: [
      { at: 11, title: "Read server/payments/stripe.ts", summary: "148 lines" },
      { at: 14, title: "Search merchantIdentifier", summary: "2 matches in 1 file" },
      { at: 17, title: "Write server/payments/apple-pay-session.ts", summary: "+58" },
      { at: 20.5, title: "Edit server/routes/checkout.ts", summary: "+12 −1" },
    ],
  },
  {
    id: "search",
    title: "Faster product search",
    kind: "thread",
    baseSeconds: 512,
    steps: [
      { at: 0, title: "Run pnpm bench search", summary: "exit 0" },
      { at: 5, title: "Read server/search/query.ts", summary: "184 lines" },
      { at: 9, title: "Edit server/search/query.ts", summary: "+22 −9" },
      { at: 13, title: "Run pnpm bench search", summary: "exit 0" },
      { at: 18, title: "Search ILIKE", summary: "6 matches in 3 files" },
      { at: 21, title: "Edit server/search/rank.ts", summary: "+8 −4" },
    ],
  },
  {
    id: "search-trigram",
    title: "Trigram index",
    kind: "fork",
    parentId: "search",
    baseSeconds: 141,
    steps: [
      { at: 0, title: "Write db/migrations/0042_trigram.sql", summary: "+14" },
      { at: 6, title: "Run pnpm db:test", summary: "exit 0" },
      { at: 12, title: "Read server/search/query.ts", summary: "184 lines" },
      { at: 17, title: "Edit server/search/query.ts", summary: "+6 −2" },
    ],
  },
  {
    id: "cart-rounding",
    title: "Fix rounding in cart totals",
    kind: "thread",
    baseSeconds: 158,
    done: { at: 0, summary: "Rounded each line before summing" },
  },
  {
    id: "orders-migration",
    title: "Migrate orders table",
    kind: "thread",
    baseSeconds: 363,
    waitingOn: "Approve: Run pnpm db:migrate",
  },
];

/** Threads already moved to Done, which stays folded. */
export const DONE_COUNT = 3;

/** The dev server the selected thread started, running since before the loop. */
const DEV_SERVER = { command: "pnpm dev", host: "localhost:5173", baseSeconds: 64 };

/** The thread open in the center panel. */
export const SELECTED_THREAD = "apple-pay";

export interface TaskState {
  title: string;
  status: TaskStatus;
}

export interface AgentFrame {
  id: string;
  title: string;
  kind: AgentKind;
  /** Nesting in the tree: 0 for threads. */
  depth: number;
  status: AgentStatus;
  /** What it does now, or how it ended. */
  activity: string;
  /** Active time in ms. */
  elapsedMs: number;
  tokens: number;
  tasks: TaskState[];
  /** The latest finished calls, oldest first, for its card's step list. */
  recentSteps: Step[];
  childIds: string[];
}

export interface ProcessFrame {
  command: string;
  host: string;
  runtimeMs: number;
}

export interface Frame {
  /** Agents present now, in tree order (parents before their children). */
  agents: AgentFrame[];
  byId: Record<string, AgentFrame>;
  /** Files the selected thread and its subagents have written or edited so far. */
  changedFiles: number;
  /** The selected thread's running process. */
  process: ProcessFrame;
}

/** Everything the shot shows `seconds` after the clock started (any value ≥ 0). */
export function frameAt(seconds: number): Frame {
  const t = loopSecond(seconds);
  const present = SCRIPT.filter((a) => (a.spawnAt ?? 0) <= t);
  const agents = present.map((a) => agentFrame(a, seconds, t, present));
  // A delegating agent's activity depends on its subagents' frames, so it's filled in after.
  for (const agent of agents) {
    if (agent.status === "working" && scriptOf(agent.id).waitsOnSubagents) {
      agent.activity = waitingOnLine(agents.filter((c) => agent.childIds.includes(c.id) && c.status === "working"));
    }
  }
  const process = { command: DEV_SERVER.command, host: DEV_SERVER.host, runtimeMs: Math.round((DEV_SERVER.baseSeconds + seconds) * 1000) };
  return { agents, byId: Object.fromEntries(agents.map((a) => [a.id, a])), changedFiles: changedFiles(present, t), process };
}

/** Where `seconds` falls in the loop, in [0, LOOP_SECONDS). */
export function loopSecond(seconds: number): number {
  return ((seconds % LOOP_SECONDS) + LOOP_SECONDS) % LOOP_SECONDS;
}

/** "3/5" for a task list, or null without tasks, like the app's TaskProgress. */
export function taskProgress(tasks: readonly TaskState[]): string | null {
  if (tasks.length === 0) return null;
  return `${tasks.filter((task) => task.status === "done").length}/${tasks.length}`;
}

/**
 * The one subagent card left open in a parent's transcript: its newest running child. The
 * others stay folded to their header, as a user would fold them, so the prompt stays in view.
 */
export function openCardId(frame: Frame, parentId: string): string | null {
  const running = frame.byId[parentId].childIds.filter((id) => frame.byId[id].status === "working");
  return running.at(-1) ?? null;
}

/** Threads at depth 0 in order, for the tree. */
export function threadsOf(frame: Frame): AgentFrame[] {
  return frame.agents.filter((a) => a.kind === "thread");
}

function agentFrame(a: ScriptedAgent, seconds: number, t: number, present: readonly ScriptedAgent[]): AgentFrame {
  const finished = a.done !== undefined && a.done.at <= t;
  const status: AgentStatus = a.waitingOn ? "waiting" : finished ? "done" : "working";
  const steps = stepsBefore(a, t);
  const current = !finished && !a.waitingOn ? steps.at(-1) : undefined;
  const active = activeSeconds(a, seconds, t);
  return {
    id: a.id,
    title: a.title,
    kind: a.kind,
    depth: depthOf(a),
    status,
    activity: a.waitingOn ?? (finished ? a.done!.summary : (current?.title ?? "Working")),
    elapsedMs: Math.round(active * 1000),
    tokens: Math.round(active * TOKENS_PER_SECOND),
    tasks: (a.tasks ?? []).map((task) => ({ title: task.title, status: taskStatusAt(task, t) })),
    // The current call is still running; its card lists the ones before it.
    recentSteps: (current ? steps.slice(0, -1) : steps).slice(-CARD_STEPS),
    childIds: present.filter((c) => c.parentId === a.id).map((c) => c.id),
  };
}

/** Whether the agent works through the whole loop, so its steps and timer carry over. */
function isCyclic(a: ScriptedAgent): boolean {
  return a.spawnAt === undefined && a.done === undefined && a.waitingOn === undefined;
}

function activeSeconds(a: ScriptedAgent, seconds: number, t: number): number {
  if (a.waitingOn) return a.baseSeconds;
  if (isCyclic(a)) return a.baseSeconds + seconds;
  const end = a.done ? Math.min(t, a.done.at) : t;
  return a.baseSeconds + end - (a.spawnAt ?? 0);
}

/** The calls started by loop second `t`, oldest first; a cyclic agent's history includes the previous loop's. */
function stepsBefore(a: ScriptedAgent, t: number): ScriptedStep[] {
  const steps = a.steps ?? [];
  const thisLoop = steps.filter((s) => s.at <= t);
  if (!isCyclic(a)) return thisLoop;
  const previousLoop = steps.filter((s) => s.at > t).map((s) => ({ ...s, at: s.at - LOOP_SECONDS }));
  return [...previousLoop, ...thisLoop];
}

/** Distinct paths written or edited by the selected thread's agents up to loop second `t`. */
function changedFiles(present: readonly ScriptedAgent[], t: number): number {
  const paths = present
    .filter((a) => rootOf(a).id === SELECTED_THREAD)
    .flatMap((a) => stepsBefore(a, t))
    .filter((s) => /^(Write|Edit) /.test(s.title))
    .map((s) => s.title.slice(s.title.indexOf(" ") + 1));
  return new Set(paths).size;
}

function rootOf(a: ScriptedAgent): ScriptedAgent {
  return a.parentId ? rootOf(scriptOf(a.parentId)) : a;
}

function taskStatusAt(task: ScriptedTask, t: number): TaskStatus {
  let status = task.initial;
  for (const [at, next] of task.changes ?? []) if (at <= t) status = next;
  return status;
}

/** The engine's line for a parent blocked on subagents: "Waiting on Payment sheet +1 more". */
function waitingOnLine(running: readonly AgentFrame[]): string {
  if (running.length === 0) return "Working";
  const more = running.length > 1 ? ` +${running.length - 1} more` : "";
  return `Waiting on ${running[0].title}${more}`;
}

function depthOf(a: ScriptedAgent): number {
  return a.parentId ? depthOf(scriptOf(a.parentId)) + 1 : 0;
}

function scriptOf(id: string): ScriptedAgent {
  const agent = SCRIPT.find((a) => a.id === id);
  if (!agent) throw new Error(`No scripted agent ${id}`);
  return agent;
}
