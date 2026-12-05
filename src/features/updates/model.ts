// App updates as a state machine: idle → checking → available → downloading → ready → installing,
// with error reachable from each step. Pure, so the controller only performs effects and reports
// what happened.

import { isActive, isDone, type AgentsState } from "@/store/agents";

/** Must match `updates.checkAutomatically` in crates/muon-core/src/preferences.rs. */
export const CHECK_AUTOMATICALLY = "updates.checkAutomatically";
/** The settings category the updates row and its setting live in. */
export const UPDATES_SECTION = "Updates";

export type UpdatePhase = "idle" | "checking" | "available" | "downloading" | "ready" | "installing" | "error";

export interface UpdateInfo {
  version: string;
  currentVersion: string;
  /** Release notes (Markdown) from latest.json; empty when it has none. */
  notes: string;
}

export interface UpdateFailure {
  stage: "check" | "download" | "install";
  message: string;
}

export interface UpdateState {
  phase: UpdatePhase;
  /** The update found by the last check, kept through download and install. */
  update: UpdateInfo | null;
  downloaded: number;
  /** The download's size, when the server reports it. */
  total: number | null;
  error: UpdateFailure | null;
  /** When the last check finished, found something or not. */
  lastChecked: number | null;
}

export type UpdateEvent =
  | { type: "checkStarted" }
  | { type: "found"; update: UpdateInfo; at: number }
  | { type: "upToDate"; at: number }
  | { type: "checkFailed"; error: string; at: number }
  | { type: "downloadStarted"; total: number | null }
  | { type: "progress"; bytes: number }
  | { type: "downloaded" }
  | { type: "downloadFailed"; error: string }
  | { type: "installStarted" }
  | { type: "installFailed"; error: string };

export const initialUpdateState: UpdateState = {
  phase: "idle",
  update: null,
  downloaded: 0,
  total: null,
  error: null,
  lastChecked: null,
};

/** A check can start only when nothing is under way; a downloaded update waits for a restart. */
export function canCheck(state: UpdateState): boolean {
  return state.phase === "idle" || state.phase === "error";
}

/** Applies one event. Events that don't fit the current phase are ignored. */
export function reduceUpdate(state: UpdateState, event: UpdateEvent): UpdateState {
  switch (event.type) {
    case "checkStarted":
      if (!canCheck(state)) return state;
      return { ...state, phase: "checking", update: null, error: null, downloaded: 0, total: null };
    case "found":
      if (state.phase !== "checking") return state;
      return { ...state, phase: "available", update: event.update, lastChecked: event.at };
    case "upToDate":
      if (state.phase !== "checking") return state;
      return { ...state, phase: "idle", lastChecked: event.at };
    case "checkFailed":
      if (state.phase !== "checking") return state;
      return { ...state, phase: "error", error: { stage: "check", message: event.error }, lastChecked: event.at };
    case "downloadStarted":
      if (state.phase !== "available" && state.phase !== "downloading") return state;
      return { ...state, phase: "downloading", downloaded: 0, total: event.total };
    case "progress":
      if (state.phase !== "downloading") return state;
      return { ...state, downloaded: state.downloaded + event.bytes };
    case "downloaded":
      if (state.phase !== "available" && state.phase !== "downloading") return state;
      return { ...state, phase: "ready" };
    case "downloadFailed":
      if (state.phase !== "available" && state.phase !== "downloading") return state;
      return { ...state, phase: "error", error: { stage: "download", message: event.error } };
    case "installStarted":
      if (state.phase !== "ready") return state;
      return { ...state, phase: "installing" };
    case "installFailed":
      if (state.phase !== "installing") return state;
      return { ...state, phase: "error", error: { stage: "install", message: event.error } };
  }
}

// ---- Reading the state ---------------------------------------------------------

/** The title bar shows an update from the moment it's found until it installs. Errors stay in Settings. */
export function showsIndicator(state: UpdateState): boolean {
  return state.phase === "available" || state.phase === "downloading" || state.phase === "ready" || state.phase === "installing";
}

/** Download progress from 0 to 1, or null when the size is unknown or nothing is downloading. */
export function downloadProgress(state: UpdateState): number | null {
  if (state.phase !== "downloading" || !state.total) return null;
  return Math.min(1, state.downloaded / state.total);
}

/** One plain line for the state, as Settings shows it. */
export function statusLine(state: UpdateState): string {
  const name = state.update ? `Muon ${state.update.version}` : "the update";
  switch (state.phase) {
    case "idle":
      return state.lastChecked === null ? "Not checked yet" : "Muon is up to date";
    case "checking":
      return "Checking for updates…";
    case "available":
      return `${name} is available`;
    case "downloading": {
      const progress = downloadProgress(state);
      return progress === null ? `Downloading ${name}…` : `Downloading ${name}… ${Math.floor(progress * 100)}%`;
    }
    case "ready":
      return `${name} is ready. Restart to update.`;
    case "installing":
      return `Installing ${name}…`;
    case "error":
      if (state.error?.stage === "download") return `Couldn't download ${name}`;
      if (state.error?.stage === "install") return `Couldn't install ${name}`;
      return "Couldn't check for updates";
  }
}

/** The updater's errors in plain words; anything unrecognized is shown as is. */
export function plainError(message: string): string {
  const text = message.toLowerCase();
  if (text.includes("signature")) return "The update's signature didn't match, so it wasn't installed.";
  if (text.includes("valid release json") || text.includes("404")) return "No release was found at the update address.";
  if (text.includes("error sending request") || text.includes("network") || text.includes("dns") || text.includes("timed out")) {
    return "Couldn't reach the update server. Check your connection.";
  }
  return message;
}

/** Release notes cut to about `max` characters at a line break, so the popover stays short. */
export function shortNotes(notes: string, max = 600): string {
  const trimmed = notes.trim();
  if (trimmed.length <= max) return trimmed;
  const cut = trimmed.lastIndexOf("\n", max);
  return `${trimmed.slice(0, cut > 0 ? cut : max).trimEnd()}\n\n…`;
}

/** Threads with an agent at work (outside Done): a restart would stop them. */
export function workingThreadCount(state: AgentsState): number {
  const roots = new Set<string>();
  for (const agent of Object.values(state.agents)) {
    if (isActive(agent.status) && !isDone(state, agent)) roots.add(agent.info.rootId);
  }
  return roots.size;
}

/** What restarting now would interrupt, or null when nothing is working. */
export function restartWarning(working: number): string | null {
  if (working === 0) return null;
  return working === 1 ? "1 thread is working. Restarting stops it." : `${working} threads are working. Restarting stops them.`;
}
