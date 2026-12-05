// Scheduled threads and reminders (docs/scheduled-threads.md): what they wait for, and how it reads. Pure.
import type { AgentId, ProjectId, Reminder, Schedule, ScheduleBase, ScheduleCondition, ToolCall } from "@/lib/protocol";
import { isActive, selectThreads, type AgentState, type AgentsState } from "@/store/agents";

/** Where a thread a schedule waits for stands, by the engine's rules. */
export type DependencyStatus = "running" | "done" | "failed" | "stopped" | "scheduled" | "deleted";

export const DEPENDENCY_LABEL: Record<DependencyStatus, string> = {
  running: "running",
  done: "done",
  failed: "failed",
  stopped: "stopped",
  scheduled: "scheduled",
  deleted: "deleted",
};

/** The `schedule_thread` tool row; the proposal card stands for it. */
export function isScheduleCall(call: ToolCall): boolean {
  return call.name === "schedule_thread";
}

/** A scheduled thread that hasn't started yet: waiting for its trigger, or blocked. */
export function isPendingSchedule(agent: AgentState): boolean {
  return agent.schedule !== null && agent.schedule.state !== "fired";
}

/**
 * Done means moved to Done, or idle after a finished turn with no subagent still running.
 * Failed and stopped threads block a schedule; deleted ones are dropped from it.
 */
export function dependencyStatus(agents: Record<AgentId, AgentState>, id: AgentId): DependencyStatus {
  const agent = agents[id];
  if (!agent) return "deleted";
  if (isPendingSchedule(agent)) return "scheduled";
  if (agent.archived) return "done";
  if (agent.status === "failed") return "failed";
  if (agent.status === "cancelled" || agent.status === "interrupted") return "stopped";
  if (agent.status === "idle" && finishedItsTurn(agent) && !hasActiveSubagent(agents, agent)) return "done";
  return "running";
}

function finishedItsTurn(agent: AgentState): boolean {
  for (let i = agent.transcript.length - 1; i >= 0; i--) {
    const item = agent.transcript[i];
    if (item.kind === "turnEnd") return item.turn === agent.turn;
  }
  return false;
}

function hasActiveSubagent(agents: Record<AgentId, AgentState>, agent: AgentState): boolean {
  return agent.children.some((id) => {
    const child = agents[id];
    return child !== undefined && (isActive(child.status) || hasActiveSubagent(agents, child));
  });
}

/** Every thread the trigger waits for, in order, without repeats. */
export function dependencyIds(trigger: readonly ScheduleCondition[]): AgentId[] {
  const ids = trigger.flatMap((c) => (c.type === "afterThreads" ? c.threadIds : []));
  return [...new Set(ids)];
}

/** The time the trigger waits for, if any (the latest, when there are several). */
export function triggerTime(trigger: readonly ScheduleCondition[]): number | null {
  const times = trigger.flatMap((c) => (c.type === "at" ? [c.time] : []));
  return times.length > 0 ? Math.max(...times) : null;
}

export interface Dependency {
  id: AgentId;
  title: string;
  status: DependencyStatus;
}

export function dependencies(agents: Record<AgentId, AgentState>, trigger: readonly ScheduleCondition[]): Dependency[] {
  return dependencyIds(trigger).map((id) => ({
    id,
    title: agents[id]?.info.title ?? "Deleted thread",
    status: dependencyStatus(agents, id),
  }));
}

/** "'UI refactor' (running), 'Theme fixes' (done)". */
export function dependencySummary(deps: readonly Dependency[]): string {
  return deps.map((d) => `‘${d.title}’ (${DEPENDENCY_LABEL[d.status]})`).join(", ");
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAY_MS = 86_400_000;

/** A local time, 24-hour: "18:00" today, "Tomorrow 18:00", or "Dec 9, 18:00". */
export function formatAt(time: number, now: number): string {
  const at = new Date(time);
  const clock = `${pad(at.getHours())}:${pad(at.getMinutes())}`;
  const days = Math.round((startOfDay(time) - startOfDay(now)) / DAY_MS);
  if (days === 0) return clock;
  if (days === 1) return `Tomorrow ${clock}`;
  return `${MONTHS[at.getMonth()]} ${at.getDate()}, ${clock}`;
}

function startOfDay(time: number): number {
  const d = new Date(time);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

function pad(n: number): string {
  return String(n).padStart(2, "0");
}

/** What a scheduled thread or a reminder waits for, and whether it's blocked. */
export type Waits = Pick<Schedule, "trigger" | "state" | "blockedReason">;

/**
 * The sidebar's second line for a pending schedule or reminder: "Waiting for UI refactor",
 * "Waiting for 2 threads", "At 18:00", or both joined; a blocked one says why.
 */
export function scheduleLine(schedule: Waits, agents: Record<AgentId, AgentState>, now: number): string {
  if (schedule.state === "blocked") return schedule.blockedReason ?? "Needs you";
  const parts: string[] = [];
  const waiting = waitingFor(schedule, agents);
  if (waiting) parts.push(waiting);
  const time = triggerTime(schedule.trigger);
  if (time !== null) parts.push(parts.length > 0 ? `at ${formatAt(time, now)}` : `At ${formatAt(time, now)}`);
  return parts.join(", then ") || "Scheduled";
}

function waitingFor(schedule: Waits, agents: Record<AgentId, AgentState>): string | null {
  const anyDone = schedule.trigger.some((c) => c.type === "afterThreads" && c.when === "anyDone");
  const deps = dependencies(agents, schedule.trigger);
  const open = deps.filter((d) => d.status !== "done" && d.status !== "deleted");
  if (open.length === 0) return null;
  if (open.length === 1) return `Waiting for ${open[0].title}`;
  return anyDone ? `Waiting for any of ${open.length} threads` : `Waiting for ${open.length} threads`;
}

/** What its worktree starts from: "Builds on the ‘UI refactor’ branch" or "Starts from main". */
export function baseLine(base: ScheduleBase, agents: Record<AgentId, AgentState>): string | null {
  if (base.threadId) {
    const title = agents[base.threadId]?.info.title;
    return title ? `Builds on the ‘${title}’ branch` : `Builds on ${base.branch ?? "its dependency’s branch"}`;
  }
  return base.branch ? `Starts from ${base.branch}` : null;
}

/** Pending scheduled threads of a project, outside Done: blocked ones first, then newest first. */
export function selectScheduledThreads(state: AgentsState, projectId: ProjectId | null): AgentState[] {
  return selectThreads(state, projectId)
    .filter((a) => !a.archived && isPendingSchedule(a))
    .sort((a, b) => Number(b.schedule?.state === "blocked") - Number(a.schedule?.state === "blocked"));
}

/** A project's threads with reminders that haven't gone off, those in Done included: they still go off. */
export function selectReminderThreads(state: AgentsState, projectId: ProjectId | null): AgentState[] {
  return selectThreads(state, projectId).filter((a) => a.reminders.length > 0);
}

export interface PendingReminder {
  threadId: AgentId;
  reminder: Reminder;
}

/** Every reminder of `threads`, blocked ones first, then the next to go off first. */
export function pendingReminders(threads: readonly AgentState[]): PendingReminder[] {
  const due = (r: Reminder) => triggerTime(r.trigger) ?? Number.MAX_SAFE_INTEGER;
  return threads
    .flatMap((t) => t.reminders.map((reminder) => ({ threadId: t.info.id, reminder })))
    .sort((a, b) => Number(b.reminder.state === "blocked") - Number(a.reminder.state === "blocked") || due(a.reminder) - due(b.reminder));
}
