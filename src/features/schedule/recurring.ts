// Recurring schedules (docs/scheduled-threads.md §9): the repeat picker's state, how a schedule
// reads ("Every Monday at 9:00", next "Mon 9:00"), and the threads its runs started. Pure.
import type { AgentId, AgentOptions, Recurrence, RecurringRequest, RecurringRun, RecurringSchedule, TimeOfDay } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";

export type RepeatKind = "daily" | "weekdays" | "weekly" | "hours" | "monthly" | "cron";

export const REPEAT_CHOICES: readonly { kind: RepeatKind; label: string }[] = [
  { kind: "daily", label: "Every day" },
  { kind: "weekdays", label: "Weekdays" },
  { kind: "weekly", label: "Weekly" },
  { kind: "hours", label: "Every few hours" },
  { kind: "monthly", label: "Monthly" },
  { kind: "cron", label: "Custom (cron)" },
];

/** The repeat picker. Every kind's fields are kept, so switching back and forth loses nothing. */
export interface RepeatDraft {
  kind: RepeatKind;
  /** "09:00", local to the schedule; for every few hours, when the first run is. */
  time: string;
  /** For weekly: 0 is Sunday, 6 Saturday. */
  days: number[];
  hours: number;
  dayOfMonth: number;
  cron: string;
}

/** A schedule being made or edited. The prompt lives in the composer. */
export interface RecurringDraft {
  title: string;
  repeat: RepeatDraft;
  /** A branch or ref like `origin/main`; "" for the project's main branch. */
  base: string;
  fetchFirst: boolean;
  folderId: string | null;
}

const WEEKDAYS = [1, 2, 3, 4, 5];
export const DAY_LETTERS = ["S", "M", "T", "W", "T", "F", "S"];
const DAY_NAMES = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const DAY_SHORT = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAY_MS = 86_400_000;
const MAX_HOURS = 24 * 31;

/** Weekly on today's weekday at 9:00: the common case, one click from done. */
export function defaultRepeat(now: number): RepeatDraft {
  const today = new Date(now);
  return { kind: "weekly", time: "09:00", days: [today.getDay()], hours: 4, dayOfMonth: today.getDate(), cron: "0 9 * * 1" };
}

export function emptyRecurringDraft(now: number): RecurringDraft {
  return { title: "", repeat: defaultRepeat(now), base: "", fetchFirst: false, folderId: null };
}

/** The picker showing `recurrence`, the rest of its fields at their defaults. */
export function repeatFrom(recurrence: Recurrence, now: number): RepeatDraft {
  const base = defaultRepeat(now);
  switch (recurrence.type) {
    case "daily":
      return { ...base, kind: "daily", time: clockInput(recurrence.at) };
    case "weekly": {
      const weekdays = sameDays(recurrence.days, WEEKDAYS);
      return { ...base, kind: weekdays ? "weekdays" : "weekly", time: clockInput(recurrence.at), days: weekdays ? base.days : [...recurrence.days] };
    }
    case "everyHours": {
      const from = new Date(recurrence.from);
      return { ...base, kind: "hours", hours: recurrence.hours, time: `${pad(from.getHours())}:${pad(from.getMinutes())}` };
    }
    case "monthly":
      return { ...base, kind: "monthly", time: clockInput(recurrence.at), dayOfMonth: recurrence.day };
    case "cron":
      return { ...base, kind: "cron", cron: recurrence.expression };
  }
}

export function draftFromSchedule(schedule: RecurringSchedule, now: number): RecurringDraft {
  return {
    title: schedule.title,
    repeat: repeatFrom(schedule.recurrence, now),
    base: schedule.base ?? "",
    fetchFirst: schedule.fetchFirst,
    folderId: schedule.folderId ?? null,
  };
}

/** What the picker says, as the engine takes it. Every few hours starts at the picked time, today or tomorrow. */
export function recurrenceOf(draft: RepeatDraft, now: number): Recurrence {
  const at = parseClock(draft.time) ?? { hour: 9, minute: 0 };
  switch (draft.kind) {
    case "daily":
      return { type: "daily", at };
    case "weekdays":
      return { type: "weekly", days: WEEKDAYS, at };
    case "weekly":
      return { type: "weekly", days: [...draft.days].sort((a, b) => a - b), at };
    case "hours":
      return { type: "everyHours", hours: draft.hours, from: nextAt(at, now) };
    case "monthly":
      return { type: "monthly", day: draft.dayOfMonth, at };
    case "cron":
      return { type: "cron", expression: draft.cron.trim().split(/\s+/).join(" ") };
  }
}

/** Why the picker can't be saved yet, or null. The engine checks cron expressions fully. */
export function repeatProblem(draft: RepeatDraft): string | null {
  if (draft.kind === "cron") {
    return draft.cron.trim().split(/\s+/).length === 5 ? null : "A cron expression has 5 fields, like 0 9 * * 1.";
  }
  if (parseClock(draft.time) === null) return "Pick a time.";
  if (draft.kind === "weekly" && draft.days.length === 0) return "Pick at least one day.";
  if (draft.kind === "hours" && !(Number.isInteger(draft.hours) && draft.hours >= 1 && draft.hours <= MAX_HOURS)) return `Every 1 to ${MAX_HOURS} hours.`;
  if (draft.kind === "monthly" && !(Number.isInteger(draft.dayOfMonth) && draft.dayOfMonth >= 1 && draft.dayOfMonth <= 31)) return "A day from 1 to 31.";
  return null;
}

export function recurringProblem(draft: RecurringDraft, prompt: string): string | null {
  if (!draft.title.trim()) return "Name it.";
  if (!prompt.trim()) return "Say what each run should do.";
  return repeatProblem(draft.repeat);
}

export function toggleDay(draft: RepeatDraft, day: number): RepeatDraft {
  const days = draft.days.includes(day) ? draft.days.filter((d) => d !== day) : [...draft.days, day].sort((a, b) => a - b);
  return { ...draft, days };
}

export function requestOf(draft: RecurringDraft, prompt: string, options: AgentOptions, now: number, timeZone: string): RecurringRequest {
  return {
    title: draft.title.trim(),
    prompt: prompt.trim(),
    recurrence: recurrenceOf(draft.repeat, now),
    timeZone,
    base: draft.base.trim() || null,
    fetchFirst: draft.fetchFirst,
    options,
    folderId: draft.folderId,
  };
}

/** How it repeats: "Every Monday at 9:00", "Weekdays at 9:00", "Every 4 hours", "Cron: 0 9 * * 1". */
export function describeRecurrence(recurrence: Recurrence): string {
  switch (recurrence.type) {
    case "daily":
      return `Every day at ${clock(recurrence.at)}`;
    case "weekly":
      return `${onDays(recurrence.days)} at ${clock(recurrence.at)}`;
    case "everyHours":
      return recurrence.hours === 1 ? "Every hour" : `Every ${recurrence.hours} hours`;
    case "monthly":
      return `Monthly on the ${ordinal(recurrence.day)} at ${clock(recurrence.at)}`;
    case "cron":
      return `Cron: ${recurrence.expression}`;
  }
}

/** Its second line in the sidebar: the next run, "Mon 9:00", or "Off". */
export function nextRunLabel(schedule: Pick<RecurringSchedule, "enabled" | "nextRun">, now: number): string {
  if (!schedule.enabled) return "Off";
  if (schedule.nextRun === undefined) return "Not again";
  return whenLabel(schedule.nextRun, now);
}

/** How the last run went: "Ran Mon 9:00", "Missed Mon 9:00", "Couldn't run Mon 9:00". */
export function lastRunLabel(run: RecurringRun, now: number): string {
  const when = whenLabel(run.due, now);
  switch (run.type) {
    case "started":
      return `Ran ${when}`;
    case "missed":
      return `Missed ${when}`;
    case "failed":
      return `Couldn't run ${when}`;
  }
}

/**
 * A moment within a week of now by its weekday ("Mon 9:00": the coming Monday, even a week out,
 * or the last one), today as "Today 9:00", else by its date.
 */
export function whenLabel(time: number, now: number): string {
  const at = new Date(time);
  const hm = `${at.getHours()}:${pad(at.getMinutes())}`;
  const days = Math.round((startOfDay(time) - startOfDay(now)) / DAY_MS);
  if (days === 0) return `Today ${hm}`;
  if (days > -7 && days <= 7) return `${DAY_SHORT[at.getDay()]} ${hm}`;
  return `${MONTHS[at.getMonth()]} ${at.getDate()}, ${hm}`;
}

/** The quiet line atop a run's thread: "From the weekly dependency check". */
export function originLine(title: string): string {
  return `From the ${lowerFirst(title)}`;
}

/** The threads a schedule's runs started, newest first. */
export function runsOf(agents: Record<AgentId, AgentState>, scheduleId: string): AgentState[] {
  return Object.values(agents)
    .filter((a) => a.info.parentId === null && a.schedule?.recurring?.scheduleId === scheduleId)
    .sort((a, b) => b.info.createdAt - a.info.createdAt);
}

/** The Scheduled group's order: on ones by their next run, then off ones by name. */
export function sortSchedules(schedules: readonly RecurringSchedule[]): RecurringSchedule[] {
  const next = (s: RecurringSchedule) => (s.enabled ? (s.nextRun ?? Number.MAX_SAFE_INTEGER) : Number.MAX_SAFE_INTEGER);
  return [...schedules].sort((a, b) => Number(!a.enabled) - Number(!b.enabled) || next(a) - next(b) || a.title.localeCompare(b.title));
}

/** This computer's time zone, which new schedules keep wherever they fire. */
export function localTimeZone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone;
}

function onDays(days: readonly number[]): string {
  if (sameDays(days, WEEKDAYS)) return "Weekdays";
  if (sameDays(days, [0, 6])) return "Weekends";
  if (days.length === 7) return "Every day";
  if (days.length === 1) return `Every ${DAY_NAMES[days[0]]}`;
  const names = days.map((d) => DAY_SHORT[d]);
  return `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

function sameDays(days: readonly number[], other: readonly number[]): boolean {
  return days.length === other.length && other.every((d) => days.includes(d));
}

function clock(at: TimeOfDay): string {
  return `${at.hour}:${pad(at.minute)}`;
}

function clockInput(at: TimeOfDay): string {
  return `${pad(at.hour)}:${pad(at.minute)}`;
}

/** "09:30" as a time of day; null when it isn't one. */
function parseClock(text: string): TimeOfDay | null {
  const match = /^(\d{1,2}):(\d{2})$/.exec(text.trim());
  if (!match) return null;
  const [hour, minute] = [Number(match[1]), Number(match[2])];
  return hour < 24 && minute < 60 ? { hour, minute } : null;
}

/** The next time `at` comes on the clock after `now`: today, or tomorrow. */
function nextAt(at: TimeOfDay, now: number): number {
  const d = new Date(now);
  d.setHours(at.hour, at.minute, 0, 0);
  if (d.getTime() <= now) d.setDate(d.getDate() + 1);
  return d.getTime();
}

function ordinal(n: number): string {
  const tens = n % 100;
  const suffix = tens >= 11 && tens <= 13 ? "th" : (["th", "st", "nd", "rd"][n % 10] ?? "th");
  return `${n}${suffix}`;
}

/** "Weekly check" → "weekly check", but "CI audit" stays: a capital that starts an acronym or a name is kept. */
function lowerFirst(text: string): string {
  const [first, second] = text;
  if (!first || (second && second !== second.toLowerCase())) return text;
  return first.toLowerCase() + text.slice(1);
}

function startOfDay(time: number): number {
  const d = new Date(time);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

function pad(n: number): string {
  return String(n).padStart(2, "0");
}
