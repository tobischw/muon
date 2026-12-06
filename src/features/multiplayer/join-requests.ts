// What a request to join says and where it shows: its wording, counts per project, which requests
// are new or gone between two lists, and whether one also gets a system notification
// (docs/multiplayer/ux.md §5). Pure.
import type { DeviceId, Project, ProjectId, RunnerSummary } from "@/lib/protocol";
import { ROLE_LABEL } from "./people";
import type { WaitingPerson } from "./requests";

/** "David (Crd-docs)": the person, and the device named in brackets after them. */
export function splitLabel(label: string): { name: string; device: string | null } {
  const match = /^(.+?)\s*\(([^()]+)\)$/.exec(label.trim());
  return match ? { name: match[1], device: match[2].trim() } : { name: label.trim(), device: null };
}

/** The project's name: one open here, or one a runner lists; null for none (a request to join the host itself). */
export function projectNameOf(projectId: ProjectId, projects: readonly Project[], runners: readonly RunnerSummary[]): string | null {
  if (!projectId) return null;
  const name = projects.find((p) => p.id === projectId)?.name ?? runners.flatMap((r) => r.projects ?? []).find((p) => p.id === projectId)?.name;
  return name ?? null;
}

/** "David wants to join shop-app as Collaborator", or without a project it can name, "… to join as …". */
export function requestHeadline(person: WaitingPerson, project: string | null): string {
  const { name } = splitLabel(person.label);
  const where = project ? ` ${project}` : "";
  return `${name} wants to join${where} as ${ROLE_LABEL[person.role]}`;
}

/** The system notification: "David wants to join shop-app", with the code to compare in the body. */
export function requestNotification(person: WaitingPerson, project: string | null): { title: string; body: string } {
  const { name } = splitLabel(person.label);
  return { title: project ? `${name} wants to join ${project}` : `${name} wants to join`, body: `Code ${person.code}` };
}

/** Let in's hover text: "Only if David reads you the same code." */
export function letInHint(person: WaitingPerson): string {
  return `Only if ${splitLabel(person.label).name} reads you the same code.`;
}

/** "just now", "4 min ago": how long they've been waiting (entries lapse after 15 minutes). */
export function askedAgo(since: number, now: number): string {
  const minutes = Math.floor((now - since) / 60_000);
  return minutes < 1 ? "just now" : `${minutes} min ago`;
}

export interface RequestCounts {
  total: number;
  byProject: Partial<Record<ProjectId, number>>;
}

/** How many people wait to be let in, overall and per project. */
export function requestCounts(waiting: readonly WaitingPerson[]): RequestCounts {
  const byProject: Partial<Record<ProjectId, number>> = {};
  for (const person of waiting) byProject[person.projectId] = (byProject[person.projectId] ?? 0) + 1;
  return { total: waiting.length, byProject };
}

/** "1 person wants to join", "3 people want to join". */
export function requestsLabel(count: number): string {
  return count === 1 ? "1 person wants to join" : `${count} people want to join`;
}

export interface RequestChanges {
  /** New, or asking again with another code: announced (again). */
  arrived: WaitingPerson[];
  /** Let in, denied or lapsed: their toast closes. */
  gone: DeviceId[];
}

/** What changed between two lists of current requests. */
export function requestChanges(before: readonly WaitingPerson[], after: readonly WaitingPerson[]): RequestChanges {
  const previous = new Map(before.map((p) => [p.device, p]));
  const still = new Set(after.map((p) => p.device));
  return {
    arrived: after.filter((p) => previous.get(p.device)?.code !== p.code),
    gone: before.filter((p) => !still.has(p.device)).map((p) => p.device),
  };
}

/**
 * Whether a new request also gets a system notification: only while Muon is in the background,
 * with notifications on, and not for another device of your own, which you just set up.
 */
export function notifiesNatively(person: WaitingPerson, context: { focused: boolean; enabled: boolean }): boolean {
  return !context.focused && context.enabled && !person.yours;
}

/** The Multiplayer panel's list: the shown project's requests first, then the rest, each oldest first. */
export function requestsFor(projectId: ProjectId, waiting: readonly WaitingPerson[]): WaitingPerson[] {
  const oldest = [...waiting].sort((a, b) => a.since - b.since);
  return [...oldest.filter((p) => p.projectId === projectId), ...oldest.filter((p) => p.projectId !== projectId)];
}
