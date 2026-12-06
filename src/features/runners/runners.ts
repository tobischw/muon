// The runners a thread can run on (docs/remote-runners.md), folded from `list_runners` and
// `runnerStatus` engine events, and what the UI says about them. Pure.
import { LOCAL_RUNNER, type RunnerId, type RunnerState, type RunnerSummary } from "@/lib/protocol";

export interface RunnersState {
  /** This Mac first, then remote runners in the order they were added. */
  list: RunnerSummary[];
  loaded: boolean;
}

export const NO_RUNNERS: RunnersState = { list: [], loaded: false };

export type RunnersAction =
  | { type: "loaded"; runners: RunnerSummary[] }
  /** A `runnerStatus` engine event, or `add_runner`'s result. */
  | { type: "status"; runner: RunnerSummary }
  | { type: "removed"; id: RunnerId }
  /** `set_default_runner` succeeded; the engine sends no event for it. */
  | { type: "defaultSet"; id: RunnerId };

export function reduceRunners(state: RunnersState, action: RunnersAction): RunnersState {
  switch (action.type) {
    case "loaded":
      return { list: localFirst(action.runners), loaded: true };
    case "status": {
      const { runner } = action;
      const known = state.list.some((r) => r.id === runner.id);
      const list = known ? state.list.map((r) => (r.id === runner.id ? runner : r)) : localFirst([...state.list, runner]);
      // Only one runner is the default; a status that says so moves it.
      return { ...state, list: runner.isDefault ? markDefault(list, runner.id) : list };
    }
    case "removed": {
      const removed = state.list.find((r) => r.id === action.id);
      const list = state.list.filter((r) => r.id !== action.id);
      // The engine falls back to this Mac when the default goes.
      return { ...state, list: removed?.isDefault ? markDefault(list, LOCAL_RUNNER) : list };
    }
    case "defaultSet":
      return { ...state, list: markDefault(state.list, action.id) };
  }
}

function localFirst(list: RunnerSummary[]): RunnerSummary[] {
  return [...list].sort((a, b) => Number(b.local) - Number(a.local));
}

function markDefault(list: RunnerSummary[], id: RunnerId): RunnerSummary[] {
  return list.map((r) => (r.isDefault === (r.id === id) ? r : { ...r, isDefault: r.id === id }));
}

/**
 * Whether a new thread in one of this Mac's projects can run there: this Mac, or a runner paired
 * over HTTP, which takes the project's code as a git bundle. Runners added with an invite serve
 * their own projects; moving one of this Mac's there isn't built yet (docs/remote-runners.md §15).
 */
export function takesThisMacsProjects(runner: RunnerSummary): boolean {
  return runner.local || (runner.kind === "own" && /^https?:\/\//.test(runner.url));
}

/** What a computer is, under its name in Settings: "Your runner · CI box", "Shared with you". */
export function computerLine(runner: RunnerSummary): string | null {
  if (runner.local) return null;
  const kind = runner.kind === "shared" ? "Shared with you" : takesThisMacsProjects(runner) ? "Your runner, paired with a token" : "Your runner";
  return [kind, runner.profile].filter(Boolean).join(" · ");
}

/** Where new threads go unless told otherwise: the default runner, else this Mac. */
export function defaultRunnerId(list: readonly RunnerSummary[]): RunnerId {
  return list.find((r) => r.isDefault)?.id ?? LOCAL_RUNNER;
}

/** The local runner's engine name is generic; the UI says where it is. */
export const THIS_MAC = "This Mac";

export function runnerName(runner: RunnerSummary): string {
  return runner.local ? THIS_MAC : runner.name;
}

export const RUNNER_STATE_LABEL: Record<RunnerState, string> = {
  connected: "Connected",
  connecting: "Connecting",
  unreachable: "Unreachable",
  authFailed: "Token refused",
  signInAgain: "Sign in again",
  disconnected: "Disconnected",
};

/** The status dot's color: the agent status colors, by what each state means for its threads. */
export const RUNNER_STATE_DOT: Record<RunnerState, string> = {
  connected: "bg-status-done",
  connecting: "bg-status-waiting",
  unreachable: "bg-status-failed",
  authFailed: "bg-status-failed",
  signInAgain: "bg-status-waiting",
  disconnected: "bg-status-waiting",
};

/** Its threads can't be reached and won't be until something changes. */
export function isDown(runner: RunnerSummary): boolean {
  return runner.state === "unreachable" || runner.state === "authFailed" || runner.state === "signInAgain" || runner.state === "disconnected";
}

/** "Studio · Unreachable": where a thread runs, for a tooltip. */
export function runnerTooltip(runner: RunnerSummary): string {
  return runner.state === "connected" ? `Runs on ${runnerName(runner)}` : `Runs on ${runnerName(runner)} · ${RUNNER_STATE_LABEL[runner.state]}`;
}

/**
 * Why a message to a thread on this runner can't be sent right now, or null when it can. The hub
 * refuses commands to any runner that isn't connected rather than queueing them.
 */
export function sendBlocked(runner: RunnerSummary | undefined): string | null {
  if (!runner || runner.state === "connected") return null;
  const name = runnerName(runner);
  // Nothing is queued for a shared host: a message sent hours later could act on a project that moved on.
  if (runner.state === "signInAgain") return `Sign in again to use ${name}.`;
  if (runner.state === "disconnected") return `Disconnected from ${name}.`;
  if (runner.kind === "shared") return runner.state === "connecting" ? `Connecting to ${name}` : runner.state === "authFailed" ? (runner.error ?? `${name} refused this Mac`) : `${name} is offline.`;
  switch (runner.state) {
    case "connecting":
      return `Connecting to ${name}`;
    case "unreachable":
      return `${name} is unreachable`;
    case "authFailed":
      return `${name} refused the token`;
  }
}

/** The one line a remote thread's view shows while its runner can't be reached, or null. */
export interface ConnectionNotice {
  text: string;
  /** Pairing again is the fix: link to Settings → Computers. */
  repair: boolean;
  /** Reconnecting is the fix: the host disconnected this Mac, and waits for the person to come back. */
  reconnect?: boolean;
}

export function connectionNotice(runner: RunnerSummary | undefined): ConnectionNotice | null {
  if (!runner) return null;
  const name = runnerName(runner);
  if (runner.state === "signInAgain") return { text: `Sign in again to use ${name}.`, repair: false };
  if (runner.state === "disconnected") return { text: `Disconnected from ${name}.`, repair: false, reconnect: true };
  if (runner.kind === "shared" && runner.state !== "connected") {
    if (runner.state === "connecting") return { text: `Connecting to ${name}…`, repair: false };
    return { text: runner.state === "authFailed" ? (runner.error ?? `${name} refused this Mac.`) : `${name} is offline.`, repair: false };
  }
  switch (runner.state) {
    case "connected":
      return null;
    case "connecting":
      return { text: `Connecting to ${name}…`, repair: false };
    case "unreachable":
      return { text: `${name} is unreachable. The thread keeps running there; updates resume when it's back.`, repair: false };
    case "authFailed":
      return { text: `${name} refused this Mac's token. The thread keeps running there.`, repair: true };
  }
}

/** What's missing from the Add runner form before it can be sent, or null. */
export function addFormProblem(url: string, token: string): string | null {
  if (!/^https?:\/\/\S+$/.test(url.trim())) return "Enter the runner's http:// or https:// URL";
  if (!token.trim()) return "Paste the token `muon-runner pair-token` printed";
  return null;
}
