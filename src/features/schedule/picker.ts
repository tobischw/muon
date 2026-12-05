// The schedule picker's state: which threads to wait for and when. Pure.
import { LOCAL_RUNNER, type AgentId, type ProjectId, type RunnerId, type ScheduleCondition, type ScheduleEdit, type WaitFor } from "@/lib/protocol";
import { selectThreads, type AgentState, type AgentsState } from "@/store/agents";
import { dependencyIds, triggerTime } from "./schedule";

export interface ScheduleDraft {
  title: string;
  prompt: string;
  /** Threads to wait for. */
  threadIds: AgentId[];
  when: WaitFor;
  /** A `datetime-local` value ("2026-12-05T18:00"), or "" for no time. */
  time: string;
}

export function emptyDraft(prompt = ""): ScheduleDraft {
  return { title: "", prompt, threadIds: [], when: "allDone", time: "" };
}

/** A draft showing an existing trigger, to edit it. */
export function draftFrom(prompt: string, trigger: readonly ScheduleCondition[], title = ""): ScheduleDraft {
  const anyDone = trigger.some((c) => c.type === "afterThreads" && c.when === "anyDone");
  const time = triggerTime(trigger);
  return {
    title,
    prompt,
    threadIds: dependencyIds(trigger),
    when: anyDone ? "anyDone" : "allDone",
    time: time === null ? "" : toLocalInput(time),
  };
}

/** Every condition the draft sets; they must all hold. */
export function triggerOf(draft: ScheduleDraft): ScheduleCondition[] {
  const trigger: ScheduleCondition[] = [];
  if (draft.threadIds.length > 0) trigger.push({ type: "afterThreads", threadIds: draft.threadIds, when: draft.when });
  const time = fromLocalInput(draft.time);
  if (time !== null) trigger.push({ type: "at", time });
  return trigger;
}

/** The draft as changes to a schedule; the title only when one was typed. */
export function editOf(draft: ScheduleDraft): ScheduleEdit {
  const title = draft.title.trim();
  return { prompt: draft.prompt.trim(), trigger: triggerOf(draft), ...(title && { title }) };
}

/** Why the draft can't be scheduled yet, or null when it can. */
export function draftProblem(draft: ScheduleDraft): string | null {
  if (!draft.prompt.trim()) return "Say what it should do.";
  if (draft.threadIds.length === 0 && draft.time === "") return "Pick threads to wait for, or a time.";
  if (draft.time !== "" && fromLocalInput(draft.time) === null) return "That time isn’t valid.";
  return null;
}

export function toggleThread(draft: ScheduleDraft, id: AgentId): ScheduleDraft {
  const threadIds = draft.threadIds.includes(id) ? draft.threadIds.filter((t) => t !== id) : [...draft.threadIds, id];
  return { ...draft, threadIds };
}

/**
 * Threads it can wait for: the project's threads and forks outside Done (plus those in `keep`,
 * already picked), newest first, minus `exclude`. With a `runner`, only threads on it: a runner's
 * scheduler can't see threads on other machines.
 */
export function candidateThreads(
  state: AgentsState,
  projectId: ProjectId,
  exclude: AgentId | null,
  keep: readonly AgentId[] = [],
  runner: RunnerId | null = null,
): AgentState[] {
  return selectThreads(state, projectId).filter(
    (a) =>
      a.info.id !== exclude &&
      (!a.archived || keep.includes(a.info.id)) &&
      (a.info.kind === "thread" || a.info.kind === "fork") &&
      (runner === null || (a.info.runner ?? LOCAL_RUNNER) === runner),
  );
}

/** Threads whose title contains every word of `query`, ignoring case. */
export function filterByTitle(threads: readonly AgentState[], query: string): AgentState[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return threads.filter((t) => words.every((w) => t.info.title.toLowerCase().includes(w)));
}

/** A time as a `datetime-local` value, in local time. */
export function toLocalInput(time: number): string {
  const d = new Date(time);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** A `datetime-local` value as ms since the epoch; null when empty or invalid. */
export function fromLocalInput(value: string): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/.exec(value);
  if (!match) return null;
  const [year, month, day, hour, minute] = match.slice(1).map(Number);
  const time = new Date(year, month - 1, day, hour, minute).getTime();
  return Number.isNaN(time) ? null : time;
}

/** The next full hour after `now`, as a picker default. */
export function nextHour(now: number): string {
  const d = new Date(now);
  d.setHours(d.getHours() + 1, 0, 0, 0);
  return toLocalInput(d.getTime());
}

export const SCHEDULE_SHORTCUT = "⌘⇧↵";

/** ⌘⇧↵ (Ctrl⇧↵ elsewhere) opens the schedule picker from the composer. */
export function isScheduleShortcut(chord: { key: string; shiftKey: boolean; metaKey: boolean; ctrlKey: boolean }): boolean {
  return chord.key === "Enter" && chord.shiftKey && (chord.metaKey || chord.ctrlKey);
}
