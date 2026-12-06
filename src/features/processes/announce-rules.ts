// Which running processes show in their thread's process dock, above the composer, and when. Pure.
import type { ProcessInfo } from "@/lib/protocol";

/** A foreground command running at least this long counts as long-running (a build, an install). */
export const LONG_RUNNING_MS = 8_000;

/** Background processes (servers, watchers) are announced as soon as they start; the user's own terminals never are. */
export function announceAtStart(process: ProcessInfo): boolean {
  return process.status.state === "running" && process.background && !process.terminal;
}

/** A foreground command is announced once it has run for `LONG_RUNNING_MS` and still is. */
export function announceLater(process: ProcessInfo, now: number): boolean {
  return process.status.state === "running" && !process.background && now - process.startedAt >= LONG_RUNNING_MS;
}

/** The thread's processes worth docking now: background ones, and others past the long-running mark. Oldest first. */
export function dockedProcesses(running: readonly ProcessInfo[], now: number): ProcessInfo[] {
  return running.filter((p) => announceAtStart(p) || announceLater(p, now)).sort((a, b) => a.startedAt - b.startedAt);
}
