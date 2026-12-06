// Pure views of the processes agents ran and the user's own terminals: ordering, counts, status,
// runtime and display strings.
import type { AgentId, ProcessId, ProcessInfo, ProcessStatus, ProjectId } from "@/lib/protocol";
import type { AgentsState } from "@/store/agents";

/** Finished processes kept in lists after the running ones; older ones only clutter. */
export const RECENT_FINISHED = 30;

/** What a status glyph shows. `failed` covers a non-zero exit and a timeout. */
export type ProcessState = "running" | "ok" | "failed" | "killed";

export function processState(status: ProcessStatus): ProcessState {
  switch (status.state) {
    case "running":
      return "running";
    case "exited":
      return status.code === 0 ? "ok" : "failed";
    case "timedOut":
      return "failed";
    case "killed":
      return "killed";
  }
}

export const STATE_LABEL: Record<ProcessState, string> = {
  running: "Running",
  ok: "Exited 0",
  failed: "Failed",
  killed: "Stopped",
};

export function isRunning(process: ProcessInfo): boolean {
  return process.status.state === "running";
}

/**
 * Running and at work: any running process but one of the user's terminals waiting at its prompt.
 * A shell left open is no work in progress; a command running in it is.
 */
export function isBusy(process: ProcessInfo): boolean {
  return isRunning(process) && (!process.terminal || !!process.foreground);
}

/** One line naming a process: its command, or for the user's terminal what runs in it. */
export function processLabel(process: ProcessInfo, max = 60): string {
  if (process.terminal) return process.foreground ?? "Your terminal";
  return shortCommand(process.command, max);
}

/** "Terminal 2": the user's terminals in a thread, numbered in the order they were opened. */
export function terminalName(process: ProcessInfo, all: readonly ProcessInfo[]): string {
  const earlier = all.filter((p) => p.terminal && p.threadId === process.threadId && p.startedAt < process.startedAt);
  return `Terminal ${earlier.length + 1}`;
}

/** The name of terminal `processId`, or plain "Terminal" once it's no longer known. */
export function selectTerminalName(state: AgentsState, processId: ProcessId): string {
  const process = state.processes[processId];
  return process ? terminalName(process, Object.values(state.processes)) : "Terminal";
}

/** A short status for headers: "Running", "Exit 1", "Timed out", "Stopped". */
export function statusText(status: ProcessStatus): string {
  switch (status.state) {
    case "running":
      return "Running";
    case "exited":
      return `Exit ${status.code}`;
    case "timedOut":
      return "Timed out";
    case "killed":
      return "Stopped";
  }
}

export interface ProcessScope {
  threadId?: AgentId | null;
  projectId?: ProjectId | null;
}

/**
 * Processes of a thread, or of a project's threads: running ones first (newest first), then the
 * most recently finished. A thread scope wins over a project scope.
 */
export function selectProcesses(state: AgentsState, scope: ProcessScope): ProcessInfo[] {
  const all = selectScopedProcesses(state, scope);
  const running = all.filter(isRunning).sort((a, b) => b.startedAt - a.startedAt);
  const finished = all
    .filter((p) => !isRunning(p))
    .sort((a, b) => (b.endedAt ?? b.startedAt) - (a.endedAt ?? a.startedAt))
    .slice(0, RECENT_FINISHED);
  return [...running, ...finished];
}

/** Every process of a thread, or of a project's threads, in no particular order. A thread scope wins. */
export function selectScopedProcesses(state: AgentsState, scope: ProcessScope): ProcessInfo[] {
  const inScope = (p: ProcessInfo) =>
    scope.threadId ? p.threadId === scope.threadId : !!scope.projectId && state.agents[p.threadId]?.info.projectId === scope.projectId;
  return Object.values(state.processes).filter(inScope);
}

/** Busy processes of `threadId`: its agents' running ones, and commands running in its terminals. */
export function selectRunningProcessCount(state: AgentsState, threadId: AgentId): number {
  return Object.values(state.processes).filter((p) => p.threadId === threadId && isBusy(p)).length;
}

/**
 * What a thread row says about processes still running after its agent stopped: "Dev server on
 * :5173 still running", "2 processes still running". Null when nothing runs. Pure.
 */
export function stillRunningText(running: readonly ProcessInfo[]): string | null {
  if (running.length === 0) return null;
  const ports = [...new Set(running.flatMap((p) => p.ports))].sort((a, b) => a - b);
  const on = ports.length > 0 ? ` on ${ports.map((port) => `:${port}`).join(", ")}` : "";
  return running.length === 1 ? `A process${on} is still running` : `${running.length} processes${on} are still running`;
}

/** The busy processes of `threadId` (see `isBusy`), oldest first (stable for selectors). */
export function selectRunningProcesses(state: AgentsState, threadId: AgentId): ProcessInfo[] {
  return Object.values(state.processes)
    .filter((p) => p.threadId === threadId && isBusy(p))
    .sort((a, b) => a.startedAt - b.startedAt);
}

// Tool rows look their process up on every store change; an index per `processes` object keeps that cheap.
const byCall = new WeakMap<AgentsState["processes"], Map<string, ProcessInfo>>();

/** The process a `bash` call started, if any. */
export function selectProcessForCall(state: AgentsState, callId: string): ProcessInfo | undefined {
  let index = byCall.get(state.processes);
  if (!index) {
    index = new Map(Object.values(state.processes).flatMap((p) => (p.callId ? [[p.callId, p] as const] : [])));
    byCall.set(state.processes, index);
  }
  return index.get(callId);
}

/** How long it ran, or has been running at `now`. */
export function processRuntime(process: ProcessInfo, now: number): number {
  return Math.max(0, (process.endedAt ?? now) - process.startedAt);
}

/** The command as a one-line title: without a leading `cd <dir> &&`, first line only, shortened. */
export function shortCommand(command: string, max = 60): string {
  const lines = command.trim().replace(/^cd\s+\S+\s+&&\s+/, "").split("\n");
  const line = lines[0].trim();
  if (line.length > max) return `${line.slice(0, max - 1)}…`;
  return lines.length > 1 ? `${line} …` : line;
}

export function portUrl(port: number): string {
  return `http://localhost:${port}`;
}
